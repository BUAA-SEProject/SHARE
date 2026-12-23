-- 用署名索引定位本层涉及的论文，再按合著证据主键查无向边的两个方向。
WITH local_edges AS (
    SELECT src.public_id AS source_id, dst.public_id AS target_id,
           a.public_id AS achievement_id, a.statistical_year, a.title
    FROM unnest($1::uuid[]) WITH ORDINALITY frontier(id, pos)
    JOIN scholars src ON src.public_id = frontier.id
    JOIN contributions own ON own.scholar_id = src.id AND own.status = 'confirmed' AND own.role_code = 'author'
    JOIN achievements a ON a.id = own.achievement_id
    JOIN contributions other ON other.achievement_id = a.id AND other.status = 'confirmed'
                           AND other.role_code = 'author' AND other.scholar_id <> src.id
    JOIN scholars dst ON dst.id = other.scholar_id
    JOIN coauthor_edge_evidences e ON e.achievement_id = a.id
         AND e.scholar_a_id = LEAST(src.id, dst.id) AND e.scholar_b_id = GREATEST(src.id, dst.id)
    WHERE src.publication_status = 'published' AND dst.publication_status = 'published'
      AND a.publication_status = 'published' AND a.type = 'paper'
      AND src.data_scope = 'real' AND dst.data_scope = 'real' AND a.data_scope = 'real' AND e.data_scope = 'real'
      AND ($2::smallint IS NULL OR a.statistical_year >= $2)
      AND ($3::smallint IS NULL OR a.statistical_year <= $3)
      AND ($4::uuid[] IS NULL OR e.topic_ids && $4)
      AND ($5::bigint[] IS NULL OR own.affiliation_org_id = ANY($5) OR other.affiliation_org_id = ANY($5))
      AND ($6::uuid[] IS NULL OR dst.public_id = ($6::uuid[])[frontier.pos::integer])
)
