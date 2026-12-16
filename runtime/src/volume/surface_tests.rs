//! Compare actual GPU vertex words and edge ordinals against a scalar oracle.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::VolumeMetadata;

type Index = [u32; 3];
type Point = ([f64; 3], [f64; 3]);

fn grid(dimensions: Index, spacing: [f64; 3], sample: impl Fn(Index) -> f32) -> VolumeGrid {
    let origin = [1.0, -2.0, 3.0];
    let values = indices(dimensions).map(sample).collect();
    VolumeGrid::new(
        VolumeMetadata {
            format: "viz-volume@1".into(),
            title: "Surface nets conformance".into(),
            provenance: "Synthetic scalar arithmetic".into(),
            data_kind: "synthetic".into(),
            frame: "local-cartesian-z-up".into(),
            order: "x-fastest".into(),
            sample_type: "float32-le".into(),
            spatial_units: "m".into(),
            value_units: "K".into(),
            dimensions,
            spacing,
            origin,
            extent: std::array::from_fn(|a| {
                [
                    origin[a],
                    origin[a] + spacing[a] * f64::from(dimensions[a] - 1),
                ]
            }),
        },
        values,
    )
    .unwrap()
}

fn indices([nx, ny, nz]: Index) -> impl Iterator<Item = Index> {
    (0..nz).flat_map(move |z| (0..ny).flat_map(move |y| (0..nx).map(move |x| [x, y, z])))
}

fn sample(grid: &VolumeGrid, point: Index) -> f64 {
    f64::from(grid.voxel(point).unwrap())
}

fn slab_corners(cell: Index, dimensions: Index) -> Vec<(Index, Index)> {
    indices([2; 3])
        .map(|corner| {
            let point = std::array::from_fn(|axis| {
                (cell[axis] + corner[axis])
                    .saturating_sub(1)
                    .min(dimensions[axis] - 1)
            });
            (corner, point)
        })
        .collect()
}

// Enumerate cube edges by pairs of corners that differ in exactly one bit.
// Geometry uses binary64 arithmetic over the exact stored binary32 samples.
fn oracle_vertices(grid: &VolumeGrid, level: f32) -> BTreeMap<Index, Point> {
    let dimensions = grid.dimensions();
    let level = f64::from(level);
    let mut vertices = BTreeMap::new();
    for cell in indices(dimensions.map(|n| n + 1)) {
        let corners = slab_corners(cell, dimensions);
        let values: Vec<_> = corners
            .iter()
            .map(|&(_, point)| sample(grid, point))
            .collect();
        let mut intersections = Vec::<[f64; 3]>::new();
        for (i, &(a_bit, a)) in corners.iter().enumerate() {
            for (j, &(b_bit, b)) in corners.iter().enumerate().skip(i + 1) {
                if a_bit.iter().zip(b_bit).filter(|(a, b)| **a != *b).count() != 1
                    || (values[i] >= level) == (values[j] >= level)
                {
                    continue;
                }
                let t = (level - values[i]) / (values[j] - values[i]);
                intersections.push(std::array::from_fn(|axis| {
                    f64::from(a[axis]) * (1.0 - t) + f64::from(b[axis]) * t
                }));
            }
        }
        if intersections.is_empty() {
            continue;
        }
        let position = std::array::from_fn(|a| {
            let sum = intersections.iter().map(|point| point[a]).sum::<f64>();
            (sum / intersections.len() as f64 + 0.5) / f64::from(dimensions[a])
        });
        let lower_gradient: [f64; 3] = std::array::from_fn(|axis| {
            // Equivalent to subtracting the two opposing four-sample
            // face sums, but pairwise differences avoid face-sum rounding.
            corners
                .iter()
                .enumerate()
                .filter(|(_, (bit, _))| bit[axis] == 0)
                .map(|(i, (bit, _))| {
                    let mut opposite = *bit;
                    opposite[axis] = 1;
                    let j = corners
                        .iter()
                        .position(|&(candidate, _)| candidate == opposite)
                        .unwrap();
                    values[i] - values[j]
                })
                .sum::<f64>()
                / grid.metadata().spacing[axis]
        });
        let length = lower_gradient
            .iter()
            .map(|value| value * value)
            .sum::<f64>()
            .sqrt();
        let normal = if length == 0.0 {
            [0.0; 3]
        } else {
            lower_gradient.map(|value| value / length)
        };
        vertices.insert(cell, (position, normal));
    }
    vertices
}

fn oracle_edges(grid: &VolumeGrid, level: f32) -> BTreeSet<(u32, Index)> {
    let dimensions = grid.dimensions();
    let level = f64::from(level);
    let mut crossings = BTreeSet::new();
    for lower in indices(dimensions) {
        for axis in 0..3 {
            let mut upper = lower;
            upper[axis] += 1;
            if upper[axis] < dimensions[axis]
                && (sample(grid, lower) >= level) != (sample(grid, upper) >= level)
            {
                crossings.insert((axis as u32, lower.map(|n| n + 1)));
            }
        }
    }
    crossings
}

fn view(level: f32) -> VolumeView {
    VolumeView {
        yaw: 0.4,
        pitch: 0.28,
        zoom: 1.85,
        threshold: level,
        opacity: 0.8,
        clip: None,
    }
}

fn check_mesh(runtime: &Runtime, grid: &VolumeGrid, level: f32) {
    let mut volume = runtime.start_volume(grid, [101, 73]).unwrap();
    volume
        .draw_style(&view(level), VolumeStyle::Surface)
        .unwrap();
    let recipe = volume.plan().surface.as_ref().unwrap();
    let expected_edges = oracle_edges(grid, level);
    let expected_vertices = oracle_vertices(grid, level);
    assert_eq!(
        runtime.inspect_volume_surface(&volume).unwrap() as usize,
        expected_edges.len()
    );

    let mesh = volume.mesh.as_ref().unwrap();
    let edges = runtime
        .read_words(&mesh.edges, expected_edges.len(), |words| words.to_vec())
        .unwrap();
    let actual_edges = edges
        .iter()
        .map(|word| {
            let [nx, ny, _] = recipe.cells;
            let linear = word / 3;
            (
                word % 3,
                [linear % nx, (linear / nx) % ny, linear / (nx * ny)],
            )
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        actual_edges.len(),
        edges.len(),
        "GPU emitted duplicate crossings"
    );
    assert_eq!(actual_edges, expected_edges);

    let vertices = runtime
        .read_words(&mesh.points, (recipe.point_bytes / 4) as usize, |words| {
            words
                .iter()
                .copied()
                .map(f32::from_bits)
                .collect::<Vec<_>>()
        })
        .unwrap();
    for (index, (position, normal)) in &expected_vertices {
        let [x, y, z] = *index;
        let [nx, ny, _] = recipe.cells;
        let offset = 8 * (x + nx * (y + ny * z)) as usize;
        let vertex = &vertices[offset..offset + 8];
        assert_eq!(vertex[3], 1.0, "active dual cell {index:?}");
        assert_eq!(vertex[7], 0.0, "normal tag at {index:?}");
        for axis in 0..3 {
            let difference = (f64::from(vertex[axis]) - position[axis]).abs();
            assert!(
                difference <= 2e-6,
                "{index:?} axis {axis}: {:?} != {position:?}",
                &vertex[..3]
            );
        }
        let actual_normal = &vertex[4..7];
        assert!(
            actual_normal.iter().all(|n| n.is_finite()),
            "{index:?} normal {actual_normal:?}"
        );
        if normal.iter().any(|n| *n != 0.0) {
            let alignment = actual_normal
                .iter()
                .zip(normal)
                .map(|(a, b)| f64::from(*a) * b)
                .sum::<f64>();
            assert!(
                (0.999_9..=1.000_1).contains(&alignment),
                "{index:?} expected downward physical normal {normal:?}, got {actual_normal:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn actual_surface_edges_and_dual_vertices_match_independent_cpu_oracle() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    // Odd/even dimensions, strongly anisotropic coordinates and exact levels.
    let planar = grid([5, 3, 4], [1.0, 3.0, 0.25], |[x, _, _]| x as f32 - 2.0);
    for level in [-2.0, -0.5, 0.0, 2.0] {
        check_mesh(&runtime, &planar, level);
    }
    let curved = grid([7, 4, 5], [0.125, 3.0, 1.5], |[x, y, z]| {
        let [x, y, z] = [x as f32 - 2.0, y as f32 - 1.0, z as f32 - 2.0];
        x * x + y * y * 0.5 + z * z * 2.0 - 3.0
    });
    check_mesh(&runtime, &curved, 0.375);
    let saddle = grid([4, 5, 3], [0.75, 0.5, 8.0], |[x, y, z]| {
        (x as f32 - 1.5) * (y as f32 - 2.0) - z as f32 + 1.0
    });
    check_mesh(&runtime, &saddle, 0.0);
}
