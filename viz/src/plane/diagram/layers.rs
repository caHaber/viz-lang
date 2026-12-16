pub(super) fn layers(
    size: usize,
    edges: &[(usize, usize)],
    allow_feedback: bool,
) -> Result<Vec<Vec<usize>>, String> {
    if size == 0 {
        return Ok(Vec::new());
    }
    let mut adj = vec![Vec::new(); size];
    for &(u, v) in edges {
        adj[u].push(v);
    }

    let mut state = vec![0u8; size];
    let mut dag = vec![Vec::new(); size];
    let mut order = Vec::with_capacity(size);

    fn dfs(
        u: usize,
        adj: &[Vec<usize>],
        allow_feedback: bool,
        state: &mut [u8],
        dag: &mut [Vec<usize>],
        order: &mut Vec<usize>,
    ) -> Result<(), String> {
        state[u] = 1;
        for &v in &adj[u] {
            if state[v] == 1 {
                if !allow_feedback {
                    return Err(format!("cycle detected at edge {u}->{v}"));
                }
            } else {
                dag[u].push(v);
                if state[v] == 0 {
                    dfs(v, adj, allow_feedback, state, dag, order)?;
                }
            }
        }
        state[u] = 2;
        order.push(u);
        Ok(())
    }

    for u in 0..size {
        if state[u] == 0 {
            dfs(u, &adj, allow_feedback, &mut state, &mut dag, &mut order)?;
        }
    }

    let mut rank = vec![0usize; size];
    for &u in order.iter().rev() {
        for &v in &dag[u] {
            rank[v] = rank[v].max(rank[u] + 1);
        }
    }

    let max_rank = rank.iter().copied().max().unwrap_or(0);
    // In a tree converging on one output, an early leaf can otherwise
    // send a long edge straight through an unrelated operation. Place
    // each input immediately before its sole consumer. Keep Sankey
    // columns, multi-output graphs and cycles on the general policy.
    if allow_feedback
        && edges.len() + 1 == size
        && dag == adj
        && dag.iter().all(|next| next.len() <= 1)
    {
        for &u in &order {
            if let [v] = dag[u].as_slice() {
                rank[u] = rank[*v] - 1;
            }
        }
    }
    let mut layers = vec![Vec::new(); max_rank + 1];
    let mut pos = vec![0usize; size];
    for (u, &r) in rank.iter().enumerate() {
        pos[u] = layers[r].len();
        layers[r].push(u);
    }

    let mut pred = vec![Vec::new(); size];
    for (u, vs) in dag.iter().enumerate() {
        for &v in vs {
            pred[v].push(u);
        }
    }

    let sort_layer = |layer: &mut [usize], nbrs: &[Vec<usize>], pos: &mut [usize]| {
        layer.sort_by(|&a, &b| {
            let bc = |u: usize| {
                let ns = &nbrs[u];
                if ns.is_empty() {
                    (pos[u], 1)
                } else {
                    (ns.iter().map(|&n| pos[n]).sum(), ns.len())
                }
            };
            let (sa, ca) = bc(a);
            let (sb, cb) = bc(b);
            (sa * cb).cmp(&(sb * ca))
        });
        for (i, &u) in layer.iter().enumerate() {
            pos[u] = i;
        }
    };

    for _ in 0..4 {
        for layer in layers.iter_mut().skip(1) {
            sort_layer(layer, &pred, &mut pos);
        }
        for layer in layers.iter_mut().rev().skip(1) {
            sort_layer(layer, &dag, &mut pos);
        }
    }

    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::layers;

    #[test]
    fn a_late_input_never_routes_through_an_unrelated_operation() {
        let edges = [
            (0, 2),
            (1, 2),
            (3, 5),
            (4, 5),
            (2, 6),
            (5, 6),
            (6, 8),
            (7, 8),
            (8, 9),
        ];
        let flow = layers(10, &edges, true).unwrap();
        let rank = |id| flow.iter().position(|layer| layer.contains(&id)).unwrap();
        for &(from, to) in &edges {
            assert_eq!(rank(from) + 1, rank(to));
        }
        assert_eq!(rank(7), rank(6));
        assert!(layers(10, &edges, false).unwrap()[0].contains(&7));
    }

    #[test]
    fn disconnected_input() {
        assert_eq!(
            layers(4, &[(0, 1)], false).unwrap(),
            vec![vec![0, 2, 3], vec![1]]
        );
    }

    #[test]
    fn feedback_cycle_and_self_loop() {
        let edges = [(0, 1), (1, 2), (2, 0), (1, 1)];
        assert_eq!(
            layers(3, &edges, true).unwrap(),
            vec![vec![0], vec![1], vec![2]]
        );
    }

    #[test]
    fn cycle_rejection() {
        assert!(layers(2, &[(0, 1), (1, 0)], false).is_err());
        assert!(layers(1, &[(0, 0)], false).is_err());
    }

    #[test]
    fn crossing_reduction() {
        assert_eq!(
            layers(4, &[(0, 3), (1, 2)], false).unwrap(),
            vec![vec![0, 1], vec![3, 2]]
        );
    }
}
