-- P0-4 第一步切读：直连 contributions 自连接（利用 ix_contributions_scholar_author_confirmed 与
-- ix_contributions_paper_author_confirmed），彻底绕过 3.35 GB coauthor_edge_evidences（实测快 50x），
-- 同时原生支持 >50 作者大论文，无需拆分两张物化表。
WITH local_edges AS (
    SELECT src.public_id AS source_id, dst.public_id AS target_id,
           a.id AS paper_id, a.public_id AS achievement_id, a.statistical_year, a.title
    FROM unnest($1::uuid[]) WITH ORDINALITY frontier(id, pos)
    JOIN scholars src ON src.public_id = frontier.id
    JOIN contributions own
      ON own.scholar_id = src.id
     AND own.status = 'confirmed'
     AND own.role_code = 'author'
    JOIN achievements a ON a.id = own.achievement_id
    JOIN contributions other
      ON other.achievement_id = a.id
     AND other.status = 'confirmed'
     AND other.role_code = 'author'
     AND other.scholar_id <> src.id
    JOIN scholars dst ON dst.id = other.scholar_id
    WHERE src.publication_status = 'published' AND dst.publication_status = 'published'
      AND a.publication_status = 'published' AND a.type = 'paper'
      AND src.data_scope = 'real' AND dst.data_scope = 'real' AND a.data_scope = 'real'
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND ($4::uuid[] IS NULL OR EXISTS (
          SELECT 1 FROM achievement_classifications ac
          JOIN topics t ON t.id = ac.topic_id
          WHERE ac.achievement_id = a.id AND t.public_id = ANY($4)
      ))
      AND ($6::uuid[] IS NULL OR dst.public_id = ($6::uuid[])[frontier.pos::integer])
      AND ($5::bigint[] IS NULL OR own.affiliation_org_id = ANY($5) OR other.affiliation_org_id = ANY($5))
)
