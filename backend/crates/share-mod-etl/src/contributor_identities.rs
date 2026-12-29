//! 一条成果内按署名顺序解析身份。下标在数据库分配新学者编号之前也能引用同一人。
use super::*;
use crate::ai::name_key;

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
    aliases: Vec<String>,
    orcid: Option<String>,
    version: i64,
    status: String,
    direct_published: bool,
}

impl Person {
    fn new(p: &Byline<'_>, orcid: Option<String>) -> Self {
        let mut person = Self {
            id: None,
            public_id: None,
            name: p.name.into(),
            normalized: p.normalized.clone(),
            aliases: Vec::new(),
            orcid,
            version: 1,
            status: "candidate".into(),
            direct_published: false,
        };
        if let Some(original) = name_key::extracted_han_name(p.name) {
            let han = name_key::to_simplified_han(&original);
            if han != p.name.trim() && name_key::pure_han_compatible(p.name, &han) {
                person.normalized = caseless::default_case_fold_str(&normalize(&han));
                // 最多两个别名，拉丁名和繁体名的规范形式一定不同。
                if let Some(latin) = name_key::clean_latin_from_bilingual(p.name) {
                    person.aliases.push(latin);
                }
                if original != han {
                    person.aliases.push(original);
                }
                person.name = han;
            }
        }
        person
    }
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
                aliases: Vec::new(),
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

    /// 批次内零查询加载：复用 BatchContext::preload 已按 scholars.id 升序预锁的全部作者映射与 ORCID 学者。
    pub(super) fn load_from_cache(
        cache: &crate::affiliations::BatchScholarCache,
        people: &[Byline<'_>],
    ) -> Self {
        let mut result = Self::default();
        let mut ids = HashMap::new();
        for p in people {
            let Some(key) = &p.key else {
                continue;
            };
            if ambiguous(&p.normalized) {
                continue;
            }
            if let Some(&cached) = cache.keys.get(key) {
                let identity = match cached {
                    crate::affiliations::CachedKey::Linked(sid) => {
                        let s = &cache.scholars[&sid];
                        let idx = result.remember(
                            Scholar {
                                id: s.id,
                                version: s.version,
                                name: s.name.clone(),
                                publication_status: s.publication_status.clone(),
                                orcid: s.orcid.clone(),
                            },
                            &mut ids,
                        );
                        if result.people[idx].public_id.is_none() {
                            result.people[idx].public_id = s.public_id;
                        }
                        Identity::Linked(idx)
                    }
                    crate::affiliations::CachedKey::Blocked => Identity::Blocked,
                };
                result.keys.insert(key.clone(), identity);
            }
            if let Some(orcid) = p.orcid.as_ref()
                && let Some(&sid) = cache.orcids.get(orcid)
            {
                let s = &cache.scholars[&sid];
                let idx = result.remember(
                    Scholar {
                        id: s.id,
                        version: s.version,
                        name: s.name.clone(),
                        publication_status: s.publication_status.clone(),
                        orcid: s.orcid.clone(),
                    },
                    &mut ids,
                );
                if result.people[idx].public_id.is_none() {
                    result.people[idx].public_id = s.public_id;
                }
                result.owners.insert(orcid.clone(), idx);
            }
        }
        result
    }

    /// 将本篇新增、补录 ORCID 或推进版本的学者写回批次缓存，供同批后续论文 O(1) 复用。
    pub(super) fn sync_to_cache(&self, cache: &mut crate::affiliations::BatchScholarCache) {
        for p in &self.people {
            let Some(id) = p.id else {
                continue;
            };
            if let Some(ref o) = p.orcid {
                cache.orcids.insert(o.clone(), id);
            }
            let prev_public = cache.scholars.get(&id).and_then(|s| s.public_id);
            cache.scholars.insert(
                id,
                crate::affiliations::CachedScholar {
                    id,
                    public_id: p.public_id.or(prev_public),
                    version: p.version,
                    name: p.name.clone(),
                    publication_status: p.status.clone(),
                    orcid: p.orcid.clone(),
                },
            );
        }
        for (key, idx) in &self.new_keys {
            if let Some(id) = self.people[*idx].id {
                cache
                    .keys
                    .insert(key.clone(), crate::affiliations::CachedKey::Linked(id));
            }
        }
    }

    fn mapped(&mut self, key: &str, raw_name: &str, orcid: Option<&str>) -> Option<Identity> {
        let identity = *self.keys.get(key)?;
        if let Identity::Linked(index) = identity {
            let person = &mut self.people[index];
            // 防止 OpenAlex 脏作者 ID 把纯汉字冲突或完全不同姓名的论文强行挂到同一学者并污染 ORCID。
            if crate::ai::name_key::names_hard_conflict(&person.name, raw_name)
                || (!crate::ai::name_key::names_orcid_compatible(&person.name, raw_name)
                    && !crate::ai::name_key::names_orcid_review_worthy(&person.name, raw_name))
            {
                return Some(Identity::Blocked);
            }
            if let Some(value) = orcid {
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
        if let Some(identity) = self.mapped(key, p.name, p.orcid.as_deref()) {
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
            self.people.push(Person::new(p, orcid));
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
        let mut aliases = vec![];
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
            aliases.push(json!(p.aliases));
            fresh.push((i, pub_n > 0, 1 + pub_n));
        }
        if !fresh.is_empty() {
            // 新学者若随公开成果一并发布，直接以最终状态与版本号落库，避免紧随其后的整表 UPDATE 与双倍索引维护。
            let inserted: Vec<(i64, Uuid)> = sqlx::query_as(
                "WITH draft AS MATERIALIZED (
                    SELECT gen_random_uuid() AS public_id,u.*
                    FROM unnest($1::text[],$2::text[],$3::text[],$4::text[],$5::bigint[],$6::jsonb[])
                    WITH ORDINALITY AS u(name,norm,orcid,status,ver,aliases,ord)
                 ), saved AS (
                    INSERT INTO scholars(public_id,name,normalized_name,orcid,data_scope,publication_status,version,aliases)
                    SELECT public_id,name,norm,orcid,$7,status,ver,ARRAY(SELECT jsonb_array_elements_text(draft.aliases))
                    FROM draft ORDER BY ord RETURNING id,public_id
                 )
                 SELECT saved.id,saved.public_id FROM saved JOIN draft USING(public_id) ORDER BY draft.ord",
            )
            .bind(names)
            .bind(norms)
            .bind(orcids)
            .bind(statuses)
            .bind(versions)
            .bind(aliases)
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
            for &(id, public_id, ver) in &updated {
                if let Some(p) = self.people.iter_mut().find(|p| p.id == Some(id)) {
                    p.public_id = Some(public_id);
                    p.version = ver;
                    p.status = "published".into();
                }
            }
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
        assert_eq!(identities.mapped("a", "Ming Li", Some("taken")), Some(same));
        assert!(identities.backfills.is_empty());
        assert_eq!(
            identities.mapped("a", "Xiaowen Wang", Some("polluted")),
            Some(Identity::Blocked)
        );
        assert_eq!(
            identities.mapped("a", "李敏", Some("polluted")),
            Some(Identity::Blocked)
        );
        assert_eq!(
            identities.mapped("a", "黎明", Some("polluted")),
            Some(Identity::Blocked)
        );
        assert!(identities.backfills.is_empty());
        assert!(!identities.owners.contains_key("polluted"));
        assert_eq!(identities.mapped("a", "李明", Some("free")), Some(same));
        assert_eq!(identities.mapped("b", "M. Li", Some("free")), Some(same));
        assert_eq!(
            identities.mapped("b", "Ming Li", Some("other")),
            Some(Identity::Blocked)
        );
        assert_eq!(
            identities.mapped("c", "李明", Some("free")),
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

#[cfg(test)]
mod normalize_tests {
    use super::*;

    fn new_person(name: &str) -> Person {
        let byline = Byline {
            name,
            normalized: caseless::default_case_fold_str(&normalize(name)),
            key: None,
            stable: true,
            orcid: None,
            order: 1,
            affiliations: &[],
        };
        Person::new(&byline, None)
    }

    #[test]
    fn new_people_keep_clean_aliases() {
        for (raw, name, aliases) in [
            ("Mingpu 明普 Qin 秦", "秦明普", vec!["Mingpu Qin"]),
            (
                "Wei-Hao 為豪 Wang 王",
                "王为豪",
                vec!["Wei-Hao Wang", "王為豪"],
            ),
            ("黃琪", "黄琪", vec!["黃琪"]),
            ("大博 关", "关大博", vec![]),
            ("Y. 云 Zheng 郑", "郑云", vec!["Y. Zheng"]),
        ] {
            let person = new_person(raw);
            assert_eq!(person.name, name, "{raw}");
            assert_eq!(person.normalized, name, "{raw}");
            assert_eq!(person.aliases, aliases, "{raw}");
        }
    }

    #[test]
    fn unchanged_or_uncertain_names_do_not_gain_aliases() {
        for raw in ["王丽", "华 黄", "Mingpu Qin", "Xiao-Feng 晓锋 Li 王"] {
            let person = new_person(raw);
            assert_eq!(person.name, raw);
            assert_eq!(person.normalized, raw.to_lowercase());
            assert!(person.aliases.is_empty());
        }
    }
}
