use share_core::AppError;
use share_domain::ScholarId;
use share_mod_stats::collaboration::CollaborationGraph;

fn scholar(id: u128) -> ScholarId {
    ScholarId(format!("{id:032x}").parse().expect("valid test UUID"))
}

#[test]
fn shortest_path_uses_ascending_scholar_ids_for_equal_hop_counts() {
    let [a, b, c, d] = [1, 2, 3, 4].map(scholar);
    let graph = CollaborationGraph::new(
        [d, c, b, a],
        [(a, d), (c, d), (b, a), (c, b), (a, b), (a, a)],
    )
    .unwrap();

    assert_eq!(graph.shortest_path(a, c).unwrap(), Some(vec![a, b, c]));
    assert_eq!(graph.shortest_path(c, a).unwrap(), Some(vec![c, b, a]));
}

#[test]
fn filtering_can_disconnect_valid_endpoints() {
    let [a, b, c, d] = [1, 2, 3, 4].map(scholar);
    let graph = CollaborationGraph::new([a, c, d], [(a, b), (b, c), (c, d)]).unwrap();

    assert_eq!(graph.shortest_path(a, c).unwrap(), None);
    assert_eq!(graph.shortest_path(a, a).unwrap(), Some(vec![a]));
}

#[test]
fn endpoint_excluded_by_filters_returns_explicit_error() {
    let [a, b] = [1, 2].map(scholar);
    let graph = CollaborationGraph::new([a], [(a, b)]).unwrap();

    assert!(matches!(
        graph.shortest_path(a, b),
        Err(AppError::Unprocessable {
            code: "ENDPOINT_OUTSIDE_SCOPE",
            ..
        })
    ));
}

#[test]
fn long_paths_are_returned_in_full() {
    let scholars: Vec<_> = (1..=250).map(scholar).collect();
    let edges = scholars.windows(2).map(|pair| (pair[0], pair[1]));
    let graph = CollaborationGraph::new(scholars.iter().copied(), edges).unwrap();

    assert_eq!(
        graph.shortest_path(scholars[0], scholars[249]).unwrap(),
        Some(scholars)
    );
}

#[test]
fn node_limit_counts_distinct_scholars() {
    assert!(CollaborationGraph::new((1..=5_000).map(scholar), []).is_ok());
    assert!(matches!(
        CollaborationGraph::new((1..=5_001).map(scholar), []),
        Err(AppError::Unprocessable {
            code: "RANGE_TOO_LARGE",
            ..
        })
    ));
}

#[test]
fn edge_limit_counts_distinct_undirected_edges() {
    let scholars: Vec<_> = (1..=634).map(scholar).collect();
    let edges: Vec<_> = scholars
        .iter()
        .enumerate()
        .flat_map(|(index, &a)| scholars[index + 1..].iter().map(move |&b| (a, b)))
        .take(200_001)
        .collect();
    let boundary = edges[..200_000]
        .iter()
        .copied()
        .chain([(scholars[1], scholars[0]), (scholars[0], scholars[0])]);
    assert!(CollaborationGraph::new(scholars.iter().copied(), boundary).is_ok());

    assert!(matches!(
        CollaborationGraph::new(scholars, edges),
        Err(AppError::Unprocessable {
            code: "RANGE_TOO_LARGE",
            ..
        })
    ));
}
