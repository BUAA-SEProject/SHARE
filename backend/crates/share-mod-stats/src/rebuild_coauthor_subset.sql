WITH eligible AS MATERIALIZED (
    SELECT a.id, a.data_scope, a.statistical_year
    FROM achievements a
    WHERE a.public_id = ANY($2::uuid[])
      AND a.type = 'paper'
      AND a.publication_status = 'published'
      AND a.data_scope = ANY($1::text[])
      AND (a.statistical_year IS NULL OR a.statistical_year <= EXTRACT(YEAR FROM CURRENT_DATE))
)
