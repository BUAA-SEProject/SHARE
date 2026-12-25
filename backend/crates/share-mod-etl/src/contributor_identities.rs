//! 一条成果内按署名顺序解析身份。下标在数据库分配新学者编号之前也能引用同一人。
use super::*;

#[derive(sqlx::FromRow)]
struct Scholar {
    id: i64,
    version: i64,
    name: String,
    publication_status: String,
    orcid: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Mapping {
    external_author_key: String,
    usable: bool,
    #[sqlx(flatten)]
    scholar: Scholar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Identity {
    Linked(usize),
    Unknown,
    Blocked,
}

struct Person {
    id: Option<i64>,
    public_id: Option<Uuid>,
    name: String,
    normalized: String,
    orcid: Option<String>,
    version: i64,
    status: String,
    direct_published: bool,
}

#[derive(Default)]
pub(crate) struct Identities {
    people: Vec<Person>,
    keys: HashMap<String, Identity>,
    owners: HashMap<String, usize>,
    new_keys: Vec<(String, usize)>,
    backfills: Vec<usize>,
    publications: Vec<usize>,
}

impl Identities {
    fn remember(&mut self, s: Scholar, ids: &mut HashMap<i64, usize>) -> usize {
        *ids.entry(s.id).or_insert_with(|| {
            let index = self.people.len();
            self.people.push(Person {
                id: Some(s.id),
                public_id: None,
                name: s.name,
                normalized: String::new(),
                orcid: s.orcid,
                version: s.version,
                status: s.publication_status,
                direct_published: false,
            });
            index
        })
    }

    pub(super) async fn load(
        tx: &mut PgTx<'_>,
        record: &Source,
        people: &[Byline<'_>],
    ) -> sqlx::Result<Self> {
        let mut result = Self::default();
        let mut keys = vec![];
        let mut orcids = vec![];
        for p in people {
            if let Some(key) = &p.key
                && !ambiguous(&p.normalized)
            {
                keys.push(key);
                orcids.extend(p.orcid.as_ref());
            }
        }
        if keys.is_empty() {
            return Ok(result);
        }
        let mut ids = HashMap::new();
        let mappings: Vec<Mapping> = sqlx::query_as(
            "SELECT m.external_author_key,s.id,s.version,s.name,s.publication_status,s.orcid,
                    m.status='active' AND s.data_scope=$3
                    AND s.publication_status IN ('candidate','published') AS usable
             FROM scholar_source_mappings m JOIN scholars s ON s.id=m.scholar_id
             WHERE m.source_id=$1 AND m.external_author_key=ANY($2)
             ORDER BY s.id FOR NO KEY UPDATE OF m,s",
        )
        .bind(record.source_id)
        .bind(keys)
        .bind(&record.data_scope)
        .fetch_all(&mut **tx)
        .await?;
        for m in mappings {
            let identity = if m.usable {
                Identity::Linked(result.remember(m.scholar, &mut ids))
            } else {
                Identity::Blocked
            };
            result.keys.insert(m.external_author_key, identity);
        }
        if !orcids.is_empty() {
            let owners: Vec<Scholar> = sqlx::query_as(
                "SELECT id,version,name,publication_status,orcid FROM scholars
                 WHERE data_scope=$1 AND orcid=ANY($2) ORDER BY id FOR NO KEY UPDATE",
            )
            .bind(&record.data_scope)
            .bind(orcids)
            .fetch_all(&mut **tx)
            .await?;
            for s in owners {
                let index = result.remember(s, &mut ids);
                if let Some(value) = &result.people[index].orcid {
                    result.owners.insert(value.clone(), index);
                }
            }
        }
        Ok(result)
    }

    fn mapped(&mut self, key: &str, orcid: Option<&str>) -> Option<Identity> {
        let identity = *self.keys.get(key)?;
        if let Identity::Linked(index) = identity
            && let Some(value) = orcid
        {
            let person = &mut self.people[index];
            if let Some(previous) = &person.orcid {
                if previous != value {
                    return Some(Identity::Blocked);
                }
            } else if !self.owners.contains_key(value) {
                person.orcid = Some(value.into());
                self.owners.insert(value.into(), index);
                self.backfills.push(index);
            }
        }
        Some(identity)
    }

    pub(super) async fn resolve(
        &mut self,
        tx: &mut PgTx<'_>,
        record: &Source,
        p: &Byline<'_>,
        create_orgs: Option<&Ids>,
    ) -> sqlx::Result<Identity> {
        let Some(key) = p.key.as_deref().filter(|_| !ambiguous(&p.normalized)) else {
            return Ok(Identity::Unknown);
        };
        if let Some(identity) = self.mapped(key, p.orcid.as_deref()) {
            return Ok(identity);
        }
        let Some(orgs) = create_orgs.filter(|_| record.trusted && p.stable) else {
            return Ok(Identity::Unknown);
        };
        let mut orcid = p.orcid.clone();
        let mut reuse = None;
        if let Some(index) = orcid
            .as_ref()
            .and_then(|value| self.owners.get(value))
            .copied()
        {
            orcid = None;
            let owner = &self.people[index];
            if compatible_owner(&owner.status, &owner.name, p.name) {
                // 本记录内尚未插入的学者没有历史排除记录。
                let blocked = match owner.id {
                    Some(id) => excluded(tx, id, record, p, orgs).await?,
                    None => false,
                };
                if !blocked {
                    reuse = Some(index);
                }
            }
        }
        let index = reuse.unwrap_or_else(|| {
            let index = self.people.len();
            if let Some(value) = &orcid {
                self.owners.insert(value.clone(), index);
            }
            self.people.push(Person {
                id: None,
                public_id: None,
                name: p.name.into(),
                normalized: p.normalized.clone(),
                orcid,
                version: 1,
                status: "candidate".into(),
                direct_published: false,
            });
            index
        });
        self.new_keys.push((key.into(), index));
        let identity = Identity::Linked(index);
        self.keys.insert(key.into(), identity);
        Ok(identity)
    }

    pub(super) fn id(&self, index: usize) -> Option<i64> {
        self.people[index].id
    }

    pub(super) fn publish(&mut self, index: usize, prior: bool) {
        let person = &mut self.people[index];
        if !prior || person.status == "candidate" {
            self.publications.push(index);
            person.status = "published".into();
        }
    }

    pub(super) async fn insert(&mut self, tx: &mut PgTx<'_>, record: &Source) -> sqlx::Result<u64> {
        let mut pub_counts: HashMap<usize, i64> = HashMap::new();
        for &idx in &self.publications {
            *pub_counts.entry(idx).or_default() += 1;
        }
        let mut names = vec![];
        let mut norms = vec![];
        let mut orcids = vec![];
        let mut statuses = vec![];
        let mut versions = vec![];
        let mut fresh = vec![];
        for (i, p) in self
            .people
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id.is_none())
        {
            let has_backfill = self.backfills.contains(&i);
            let pub_n = if has_backfill {
                0
            } else {
                pub_counts.get(&i).copied().unwrap_or(0)
            };
            names.push(&p.name);
            norms.push(&p.normalized);
            orcids.push(if has_backfill {
                None
            } else {
                p.orcid.as_deref()
            });
            statuses.push(if pub_n > 0 { "published" } else { "candidate" });
            versions.push(1 + pub_n);
            fresh.push((i, pub_n > 0, 1 + pub_n));
        }
        if !fresh.is_empty() {
            // 新学者若随公开成果一并发布，直接以最终状态与版本号落库，避免紧随其后的整表 UPDATE 与双倍索引维护。
            let inserted: Vec<(i64, Uuid)> = sqlx::query_as(
                "WITH draft AS MATERIALIZED (
                    SELECT gen_random_uuid() AS public_id,u.* FROM unnest($1::text[],$2::text[],$3::text[],$4::text[],$5::bigint[])
                    WITH ORDINALITY AS u(name,norm,orcid,status,ver,ord)
                 ), saved AS (
                    INSERT INTO scholars(public_id,name,normalized_name,orcid,data_scope,publication_status,version)
                    SELECT public_id,name,norm,orcid,$6,status,ver FROM draft ORDER BY ord RETURNING id,public_id
                 )
                 SELECT saved.id,saved.public_id FROM saved JOIN draft USING(public_id) ORDER BY draft.ord",
            )
            .bind(names)
            .bind(norms)
            .bind(orcids)
            .bind(statuses)
            .bind(versions)
            .bind(&record.data_scope)
            .fetch_all(&mut **tx)
            .await?;
            if inserted.len() != fresh.len() {
                return Err(sqlx::Error::RowNotFound);
            }
            for (&(i, direct_pub, ver), (id, public_id)) in fresh.iter().zip(inserted) {
                let person = &mut self.people[i];
                person.id = Some(id);
                person.public_id = Some(public_id);
                person.version = ver;
                person.direct_published = direct_pub;
            }
        }
        if !self.new_keys.is_empty() {
            let (keys, ids): (Vec<_>, Vec<_>) =
                self.new_keys.iter().map(|(k, i)| (k, self.id(*i))).unzip();
            sqlx::query(
                "INSERT INTO scholar_source_mappings(source_id,external_author_key,scholar_id,origin_scholar_id,evidence)
                 SELECT $1,k,id,id,$4 FROM unnest($2::text[],$3::bigint[]) AS u(k,id)")
                .bind(record.source_id).bind(keys).bind(ids)
                .bind(record.evidence("source_worker / SP02 来源内作者标识")).execute(&mut **tx).await?;
        }
        self.flush_backfills(tx).await?;
        Ok(fresh.len() as u64)
    }

    pub(super) async fn flush_backfills(&mut self, tx: &mut PgTx<'_>) -> sqlx::Result<()> {
        for index in self.backfills.drain(..) {
            let p = &mut self.people[index];
            p.version = sqlx::query_scalar(
                "UPDATE scholars SET orcid=$2,version=version+1,updated_at=now()
                 WHERE id=$1 AND orcid IS NULL RETURNING version",
            )
            .bind(p.id)
            .bind(&p.orcid)
            .fetch_one(&mut **tx)
            .await?;
        }
        Ok(())
    }

    pub(super) async fn publish_all(
        &mut self,
        tx: &mut PgTx<'_>,
        scope: &str,
    ) -> sqlx::Result<Vec<(ScholarId, i64)>> {
        if self.publications.is_empty() {
            return Ok(vec![]);
        }
        let mut rows: Vec<(i64, Uuid, i64)> = Vec::new();
        let mut seen_direct = HashSet::new();
        let mut ids = Vec::new();
        let mut expected = Vec::new();
        for &i in &self.publications {
            let p = &self.people[i];
            if p.direct_published {
                if seen_direct.insert(i) {
                    rows.push((
                        p.id.ok_or(sqlx::Error::RowNotFound)?,
                        p.public_id.ok_or(sqlx::Error::RowNotFound)?,
                        p.version,
                    ));
                }
            } else {
                ids.push(p.id);
                expected.push(p.version);
            }
        }
        if !ids.is_empty() {
            // 已公开学者新增署名也要推进版本。同一学者的多次推进合并为一次更新。
            let updated: Vec<(i64, Uuid, i64)> = sqlx::query_as(
                "UPDATE scholars s SET publication_status='published',version=s.version+u.n,updated_at=now()
                 FROM (SELECT id,expected,count(*) AS n
                       FROM unnest($1::bigint[],$3::bigint[]) AS x(id,expected) GROUP BY id,expected) u
                 WHERE s.id=u.id AND s.version=u.expected AND s.data_scope=$2
                   AND s.publication_status IN ('candidate','published')
                 RETURNING s.id,s.public_id,s.version",
            )
            .bind(ids)
            .bind(scope)
            .bind(expected)
            .fetch_all(&mut **tx)
            .await?;
            rows.extend(updated);
        }
        self.publication_events(rows)
    }

    fn publication_events(
        &self,
        rows: Vec<(i64, Uuid, i64)>,
    ) -> sqlx::Result<Vec<(ScholarId, i64)>> {
        let mut versions = rows
            .into_iter()
            .map(|(id, public_id, v)| (id, (public_id, v)))
            .collect::<HashMap<_, _>>();
        let mut events = Vec::with_capacity(self.publications.len());
        for &index in self.publications.iter().rev() {
            let id = self.id(index).ok_or(sqlx::Error::RowNotFound)?;
            let (public_id, version) = versions.get_mut(&id).ok_or(sqlx::Error::RowNotFound)?;
            events.push((ScholarId(*public_id), *version));
            *version -= 1;
        }
        events.reverse();
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_publications_follow_byline_order_and_returned_versions() {
        let mut identities = Identities::default();
        let mut ids = HashMap::new();
        for id in [7, 8] {
            identities.remember(
                Scholar {
                    id,
                    version: 3,
                    name: "张华".into(),
                    publication_status: "published".into(),
                    orcid: None,
                },
                &mut ids,
            );
        }
        identities.publications = vec![0, 1, 0];
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(
            identities
                .publication_events(vec![(8, b, 4), (7, a, 5)])
                .unwrap(),
            [(ScholarId(a), 4), (ScholarId(b), 4), (ScholarId(a), 5)]
        );
        assert!(identities.publication_events(vec![(7, a, 5)]).is_err());
    }

    #[test]
    fn backfill_is_shared_by_aliases_but_never_overwrites_an_owner_or_tombstone() {
        let mut identities = Identities::default();
        let index = identities.remember(
            Scholar {
                id: 7,
                version: 3,
                name: "李明".into(),
                publication_status: "candidate".into(),
                orcid: None,
            },
            &mut HashMap::new(),
        );
        let same = Identity::Linked(index);
        identities.keys.extend([
            ("a".into(), same),
            ("b".into(), same),
            ("c".into(), Identity::Blocked),
        ]);
        identities.owners.insert("taken".into(), 1);
        assert_eq!(identities.mapped("a", Some("taken")), Some(same));
        assert!(identities.backfills.is_empty());
        assert_eq!(identities.mapped("a", Some("free")), Some(same));
        assert_eq!(identities.mapped("b", Some("free")), Some(same));
        assert_eq!(
            identities.mapped("b", Some("other")),
            Some(Identity::Blocked)
        );
        assert_eq!(
            identities.mapped("c", Some("free")),
            Some(Identity::Blocked)
        );
        assert_eq!(identities.backfills, [index]);
        assert_eq!(identities.owners["free"], index);
        identities.publish(index, false);
        identities.publish(index, true);
        identities.publish(index, false);
        assert_eq!(identities.publications, [index, index]);
    }
}
