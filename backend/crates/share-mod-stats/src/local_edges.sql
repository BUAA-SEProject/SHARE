-- 每条证据只存一次，按两个端点分别查找当前学者的合作者。
WITH local_edges AS (
    SELECT src.public_id AS source_id, dst.public_id AS target_id,
           a.id AS paper_id, a.public_id AS achievement_id, a.statistical_year, a.title
    FROM unnest($1::uuid[]) WITH ORDINALITY frontier(id, pos)
    JOIN scholars src ON src.public_id = frontier.id
    CROSS JOIN LATERAL (
        SELECT scholar_b_id AS partner_id, achievement_id
        FROM coauthor_edge_evidences WHERE data_scope = 'real' AND scholar_a_id = src.id
        UNION ALL
        SELECT scholar_a_id, achievement_id
        FROM coauthor_edge_evidences WHERE data_scope = 'real' AND scholar_b_id = src.id
        UNION ALL
        SELECT partner.scholar_id, own.achievement_id
        FROM coauthor_large_paper_authors own
        JOIN coauthor_large_paper_authors partner ON partner.achievement_id = own.achievement_id
                                                AND partner.scholar_id <> own.scholar_id
        WHERE own.data_scope = 'real' AND own.scholar_id = src.id
    ) e
    JOIN achievements a ON a.id = e.achievement_id
    JOIN scholars dst ON dst.id = e.partner_id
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
      AND EXISTS (
          SELECT 1 FROM contributions own
          JOIN contributions other ON other.achievement_id = own.achievement_id
          WHERE own.achievement_id = a.id AND own.scholar_id = src.id AND other.scholar_id = dst.id
            AND own.status = 'confirmed' AND own.role_code = 'author'
            AND other.status = 'confirmed' AND other.role_code = 'author'
            AND ($5::bigint[] IS NULL OR own.affiliation_org_id = ANY($5) OR other.affiliation_org_id = ANY($5))
      )
)
