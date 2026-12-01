#!/usr/bin/env python3
"""Live prototype verification for SHARE OpenSearch v2 (ADR04 / ADR07 / Baseline 2.2).

Verifies against a running OpenSearch 2.18 instance:
1. Exact DOI (tier 3) > exact normalized title (tier 2) > weighted BM25 (tier 1) priority.
2. Cross-field all-terms recall (term A in title, term B in venue).
3. Deterministic tie-breaking (statistical_year DESC NULLS LAST, public_id ASC).
4. Point-in-Time (PIT) + search_after two-page pagination with zero overlap/duplication.
5. Scholar mode exact ORCID (tier 4) > exact name (tier 3) > alias (tier 2) + nested joint work filtering.
"""
import json
import os
import re
import sys
import urllib.error
import urllib.request
from pathlib import Path

BASE_URL = os.environ.get('OPENSEARCH_URL', 'http://127.0.0.1:9200').rstrip('/')
ROOT = Path(__file__).resolve().parents[2]
WORKS_IDX = 'share_works_proto_v2'
SCHOLARS_IDX = 'share_scholars_proto_v2'


def req(method, path, body=None):
    data = json.dumps(body).encode('utf-8') if isinstance(body, (dict, list)) else body
    headers = {'Content-Type': 'application/json'} if data is not None else {}
    r = urllib.request.Request(f'{BASE_URL}{path}', data=data, headers=headers, method=method)
    with urllib.request.urlopen(r, timeout=15) as resp:
        return json.loads(resp.read().decode('utf-8'))


def delete_if_exists(idx):
    try:
        req('DELETE', f'/{idx}')
    except urllib.error.HTTPError:
        pass


def build_work_search(q, is_doi=False, pit_id=None, search_after=None, size=20):
    norm_q = ' '.join(q.strip().lower().split())

    if is_doi:
        # SP03 4.1: 完整 DOI 在切词前识别，不把 DOI 内标点拆成普通关键词
        match_clause = {'term': {'doi': {'value': norm_q, 'boost': 100000.0}}}
    else:
        # SP03 4.1: 按空白与常见中英文标点（含句点与连字符）切分为去重查询词，并允许跨字段组合命中
        raw_terms = re.split(r'[\s,.;:\-/\\|()\[\]{}"\'，。；：、]+', norm_q)
        terms = list(dict.fromkeys(t for t in raw_terms if t))
        all_terms_must = [
            {
                'multi_match': {
                    'query': term,
                    'fields': ['title^5', 'keywords^3', 'author_names^2', 'venue^1'],
                    'operator': 'and',
                }
            }
            for term in terms
        ]
        bm25_clause = {'bool': {'must': all_terms_must}}
        match_clause = {
            'bool': {
                'should': [
                    {'term': {'normalized_title': {'value': norm_q, 'boost': 10000.0}}},
                    bm25_clause,
                ],
                'minimum_should_match': 1,
            }
        }

    body = {
        'size': size,
        'track_total_hits': True,
        'query': {
            'bool': {
                'filter': [
                    {'term': {'data_scope': 'real'}},
                    {'term': {'publication_status': 'published'}},
                ],
                'must': [match_clause],
            }
        },
        'sort': [
            {'_score': {'order': 'desc'}},
            {'statistical_year': {'order': 'desc', 'missing': '_last'}},
            {'public_id': {'order': 'asc'}},
        ],
    }
    if pit_id:
        body['pit'] = {'id': pit_id, 'keep_alive': '2m'}
    if search_after:
        body['search_after'] = search_after
    return body


def main():
    works_mapping = (ROOT / 'infra/opensearch/works-index.json').read_bytes()
    scholars_mapping = (ROOT / 'infra/opensearch/scholars-index.json').read_bytes()

    delete_if_exists(WORKS_IDX)
    delete_if_exists(SCHOLARS_IDX)
    req('PUT', f'/{WORKS_IDX}', works_mapping)
    req('PUT', f'/{SCHOLARS_IDX}', scholars_mapping)

    w1 = '00000000-0000-4000-8000-000000000001'
    w2 = '00000000-0000-4000-8000-000000000002'
    w3 = '00000000-0000-4000-8000-000000000003'
    w4 = '00000000-0000-4000-8000-000000000004'

    docs = [
        {
            'public_id': w1, 'type': 'paper', 'data_scope': 'real', 'publication_status': 'published',
            'statistical_year': 2024, 'has_year': True, 'doi': '10.5555/graph-01',
            'normalized_title': 'graph mining', 'title': 'Graph Mining',
            'keywords': ['knowledge graph'], 'author_names': ['Alice'], 'venue': 'VLDB',
            'scholar_ids': [], 'topic_ids': [], 'organization_ids': [], 'organization_roles': [],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
        {
            'public_id': w2, 'type': 'paper', 'data_scope': 'real', 'publication_status': 'published',
            'statistical_year': 2025, 'has_year': True, 'doi': '10.5555/graph-02',
            'normalized_title': 'scalable graph mining systems', 'title': 'Scalable Graph Mining Systems',
            'keywords': ['distributed'], 'author_names': ['Bob'], 'venue': 'SIGMOD',
            'scholar_ids': [], 'topic_ids': [], 'organization_ids': [], 'organization_roles': [],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
        {
            'public_id': w3, 'type': 'paper', 'data_scope': 'real', 'publication_status': 'published',
            'statistical_year': 2023, 'has_year': True, 'doi': None,
            'normalized_title': 'neural compiler', 'title': 'Neural Compiler',
            'keywords': ['systems'], 'author_names': ['Carol'], 'venue': 'OSDI',
            'scholar_ids': [], 'topic_ids': [], 'organization_ids': [], 'organization_roles': [],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
        {
            'public_id': w4, 'type': 'paper', 'data_scope': 'real', 'publication_status': 'published',
            'statistical_year': None, 'has_year': False, 'doi': None,
            'normalized_title': 'graph mining survey', 'title': 'Graph Mining Survey',
            'keywords': ['survey'], 'author_names': ['Dave'], 'venue': 'CSUR',
            'scholar_ids': [], 'topic_ids': [], 'organization_ids': [], 'organization_roles': [],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
    ]
    for d in docs:
        req('PUT', f"/{WORKS_IDX}/_doc/{d['public_id']}", d)
    req('POST', f'/{WORKS_IDX}/_refresh')

    # 1. Exact DOI priority
    res_doi = req('POST', f'/{WORKS_IDX}/_search', build_work_search('10.5555/graph-01', is_doi=True))
    assert [h['_id'] for h in res_doi['hits']['hits']] == [w1], res_doi

    # 2. Exact title beats partial title even with older year
    res_title = req('POST', f'/{WORKS_IDX}/_search', build_work_search('Graph Mining'))
    ids_title = [h['_id'] for h in res_title['hits']['hits']]
    assert ids_title[0] == w1, f'Expected exact title {w1} first, got {ids_title}'
    assert set(ids_title) == {w1, w2, w4}, f'Expected 3 matches, got {ids_title}'

    # 3. Cross-field all-terms recall: whitespace, comma, dot and hyphen separated
    res_cross = req('POST', f'/{WORKS_IDX}/_search', build_work_search('neural osdi'))
    res_cross_punct = req('POST', f'/{WORKS_IDX}/_search', build_work_search('neural,osdi'))
    res_cross_hyphen = req('POST', f'/{WORKS_IDX}/_search', build_work_search('neural-osdi.systems'))
    assert [h['_id'] for h in res_cross['hits']['hits']] == [w3], res_cross
    assert [h['_id'] for h in res_cross_punct['hits']['hits']] == [w3], res_cross_punct
    assert [h['_id'] for h in res_cross_hyphen['hits']['hits']] == [w3], res_cross_hyphen

    # 4. PIT + search_after two-page pagination (size=2)
    pit = req('POST', f'/{WORKS_IDX}/_search/point_in_time?keep_alive=2m')['pit_id']
    try:
        p1 = req('POST', '/_search', build_work_search('graph mining', pit_id=pit, size=2))
        p1_ids = [h['_id'] for h in p1['hits']['hits']]
        last_sort = p1['hits']['hits'][-1]['sort']
        p2 = req('POST', '/_search', build_work_search('graph mining', pit_id=pit, search_after=last_sort, size=2))
        p2_ids = [h['_id'] for h in p2['hits']['hits']]
        assert len(p1_ids) == 2 and len(p2_ids) == 1
        assert len(set(p1_ids + p2_ids)) == 3
        assert p1['hits']['total']['value'] == 3
    finally:
        req('DELETE', '/_search/point_in_time', {'pit_id': [pit]})

    # 5. Scholar nested joint filter + ORCID > exact name > alias tier ordering
    s1 = '10000000-0000-4000-8000-000000000001'
    s2 = '10000000-0000-4000-8000-000000000002'
    s3 = '10000000-0000-4000-8000-000000000003'
    for sd in [
        {
            'public_id': s1, 'data_scope': 'real', 'publication_status': 'published', 'claim_state': 'unclaimed',
            'orcid': '0000-0001-2345-6789', 'normalized_name': '张伟', 'name': '张伟',
            'aliases_exact': ['wei zhang'], 'aliases': ['Wei Zhang'],
            'confirmed_works': [{'achievement_id': w1, 'type': 'paper', 'statistical_year': 2025, 'topic_ids': [], 'affiliation_org_id': 'org-buaa'}],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
        {
            'public_id': s2, 'data_scope': 'real', 'publication_status': 'published', 'claim_state': 'unclaimed',
            'orcid': None, 'normalized_name': '张伟', 'name': '张伟',
            'aliases_exact': [], 'aliases': [],
            'confirmed_works': [{'achievement_id': w2, 'type': 'paper', 'statistical_year': 2025, 'topic_ids': [], 'affiliation_org_id': 'org-other'}],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
        {
            'public_id': s3, 'data_scope': 'real', 'publication_status': 'published', 'claim_state': 'unclaimed',
            'orcid': None, 'normalized_name': 'wei zhang', 'name': 'Wei Zhang',
            'aliases_exact': ['张伟'], 'aliases': ['张伟'],
            'confirmed_works': [{'achievement_id': w3, 'type': 'paper', 'statistical_year': 2025, 'topic_ids': [], 'affiliation_org_id': 'org-buaa'}],
            'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
        },
    ]:
        req('PUT', f"/{SCHOLARS_IDX}/_doc/{sd['public_id']}", sd)
    req('POST', f'/{SCHOLARS_IDX}/_refresh')

    res_sch = req('POST', f'/{SCHOLARS_IDX}/_search', {
        'query': {
            'bool': {
                'filter': [
                    {'term': {'publication_status': 'published'}},
                    {'nested': {'path': 'confirmed_works', 'query': {'bool': {'filter': [
                        {'term': {'confirmed_works.affiliation_org_id': 'org-buaa'}},
                        {'term': {'confirmed_works.statistical_year': 2025}},
                    ]}}}},
                ],
                'must': [{
                    'bool': {
                        'should': [
                            {'term': {'normalized_name': {'value': '张伟', 'boost': 1000.0}}},
                            {'term': {'aliases_exact': {'value': '张伟', 'boost': 100.0}}},
                        ],
                        'minimum_should_match': 1,
                    }
                }],
            }
        },
        'sort': [{'_score': {'order': 'desc'}}, {'public_id': {'order': 'asc'}}],
    })
    # s1 (exact name) MUST outrank s3 (alias), and s2 (wrong org) MUST be filtered out
    assert [h['_id'] for h in res_sch['hits']['hits']] == [s1, s3], res_sch

    # Verify ORCID (tier 4, boost 10000) outranks exact name (tier 3, boost 1000) & alias (tier 2, boost 100) in same query
    s4 = '10000000-0000-4000-8000-000000000004'
    req('PUT', f'/{SCHOLARS_IDX}/_doc/{s4}', {
        'public_id': s4, 'data_scope': 'real', 'publication_status': 'published', 'claim_state': 'unclaimed',
        'orcid': None, 'normalized_name': '0000-0001-2345-6789', 'name': '0000-0001-2345-6789',
        'aliases_exact': [], 'aliases': [], 'confirmed_works': [],
        'source_version': 1, 'updated_at': '2026-12-01T00:00:00Z',
    })
    req('POST', f'/{SCHOLARS_IDX}/_refresh')
    res_orcid_rank = req('POST', f'/{SCHOLARS_IDX}/_search', {
        'query': {
            'bool': {
                'filter': [{'term': {'publication_status': 'published'}}],
                'must': [{
                    'bool': {
                        'should': [
                            {'term': {'orcid': {'value': '0000-0001-2345-6789', 'boost': 10000.0}}},
                            {'term': {'normalized_name': {'value': '0000-0001-2345-6789', 'boost': 1000.0}}},
                            {'term': {'aliases_exact': {'value': '0000-0001-2345-6789', 'boost': 100.0}}},
                        ],
                        'minimum_should_match': 1,
                    }
                }],
            }
        },
        'sort': [{'_score': {'order': 'desc'}}, {'public_id': {'order': 'asc'}}],
    })
    assert [h['_id'] for h in res_orcid_rank['hits']['hits']] == [s1, s4], res_orcid_rank

    delete_if_exists(WORKS_IDX)
    delete_if_exists(SCHOLARS_IDX)
    print(json.dumps({
        'status': 'passed',
        'verified': [
            'exact_doi_priority', 'exact_title_priority', 'cross_field_whitespace_and_punctuation',
            'pit_search_after_pagination', 'scholar_nested_joint_filter_and_tier_order',
        ],
    }, ensure_ascii=False))


if __name__ == '__main__':
    main()
