//! Optional device-side occupancy for the existing linked projection panel.
use super::{LinkedInput, LinkedRefresh, LinkedSurface};
use crate::{Runtime, error};
use std::sync::Mutex;
use viz_lang_compiler::{LinkedDensityRecipe, VizResult};

#[cfg(not(target_arch = "wasm32"))]
const WORD: u64 = size_of::<u32>() as u64;
#[cfg(not(target_arch = "wasm32"))]
const INSPECTION_BYTES: u64 = 3 * WORD;

/// Logical device work for this surface. Density does not upload coordinates
/// or count data. Inspection accounts for completed explicit copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkedDensityActivity {
    pub revision: u64,
    pub full_dispatches: u64,
    pub brush_dispatches: u64,
    pub draws: u64,
    pub clear_bytes: u64,
    pub inspection_bytes: u64,
    pub automatic_readback_bytes: u64,
}

/// Exact occupancy of one normalized projection cell for a submitted revision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkedDensityCell {
    pub column: u32,
    pub row: u32,
    pub all: u32,
    pub selected: u32,
    pub normalized_min: [f32; 2],
    pub normalized_max: [f32; 2],
    pub revision: u64,
    pub bytes: u64,
}

pub(super) struct Density {
    pub recipe: LinkedDensityRecipe,
    pub(super) buffer: wgpu::Buffer,
    full: wgpu::ComputePipeline,
    full_group: wgpu::BindGroup,
    brush: wgpu::ComputePipeline,
    brush_group: wgpu::BindGroup,
    cells: wgpu::RenderPipeline,
    cells_group: wgpu::BindGroup,
    groups: u32,
    activity: Mutex<LinkedDensityActivity>,
}

impl Density {
    pub(super) fn new(
        runtime: &Runtime,
        input: &LinkedInput<'_>,
        settings: &wgpu::Buffer,
        capacity: u32,
        recipe: LinkedDensityRecipe,
        wgsl: String,
    ) -> VizResult<Self> {
        use wgpu::BufferUsages as Usage;
        let device = runtime.device_handle();
        let limits = device.limits();
        let groups = capacity
            .div_ceil(recipe.workgroup_rows)
            .clamp(1, recipe.max_groups);
        let storage_bindings = if recipe.counted { 4 } else { 3 };
        if recipe.bytes > limits.max_buffer_size
            || recipe.bytes > limits.max_storage_buffer_binding_size
            || groups > limits.max_compute_workgroups_per_dimension
            || recipe.workgroup_rows > limits.max_compute_invocations_per_workgroup
            || recipe.workgroup_rows > limits.max_compute_workgroup_size_x
            || storage_bindings > limits.max_storage_buffers_per_shader_stage
            || limits.max_bindings_per_bind_group <= 12
        {
            return Err(error("linked projection density exceeds device limits"));
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("linked projection density"),
            size: recipe.bytes,
            usage: Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST | Usage::INDIRECT,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("checked linked projection density"),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        let bind = |layout: &wgpu::BindGroupLayout, label, buffers: &[(u32, &wgpu::Buffer)]| {
            let entries: Vec<_> = buffers
                .iter()
                .map(|&(binding, buffer)| wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &entries,
            })
        };
        let mut compute_buffers = vec![(0, input.rows), (1, input.domain), (2, settings)];
        if let Some(counted) = &input.counted {
            compute_buffers.push((5, counted.count));
        }
        compute_buffers.push((11, &buffer));
        let compute = |entry| {
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            });
            let group = bind(&pipeline.get_bind_group_layout(0), entry, &compute_buffers);
            (pipeline, group)
        };
        let (full, full_group) = compute(recipe.full_entry);
        let (brush, brush_group) = compute(recipe.brush_entry);
        let cells = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("draw linked density cells"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(recipe.vertex_entry),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(recipe.fragment_entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let cells_group = bind(
            &cells.get_bind_group_layout(0),
            "linked density cells",
            &[(2, settings), (12, &buffer)],
        );
        Ok(Self {
            recipe,
            buffer,
            full,
            full_group,
            brush,
            brush_group,
            cells,
            cells_group,
            groups,
            activity: Mutex::default(),
        })
    }

    pub(super) fn activity(&self) -> LinkedDensityActivity {
        *self.activity.lock().expect("density activity lock")
    }

    pub(super) fn encode(&self, encoder: &mut wgpu::CommandEncoder, refresh: LinkedRefresh) {
        let (pipeline, group, bytes) = match refresh {
            LinkedRefresh::Full => {
                encoder.clear_buffer(&self.buffer, 0, None);
                (&self.full, &self.full_group, self.recipe.bytes)
            }
            LinkedRefresh::Brush => {
                let clear = self.recipe.brush_clear;
                encoder.clear_buffer(&self.buffer, clear.offset, Some(clear.bytes));
                (&self.brush, &self.brush_group, clear.bytes)
            }
            LinkedRefresh::Draw => return,
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("reduce linked projection density"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(self.groups, 1, 1);
        let mut activity = self.activity.lock().expect("density activity lock");
        activity.revision += 1;
        activity.clear_bytes += bytes;
        match refresh {
            LinkedRefresh::Full => activity.full_dispatches += 1,
            LinkedRefresh::Brush => activity.brush_dispatches += 1,
            LinkedRefresh::Draw => unreachable!(),
        }
    }

    pub(super) fn draw_orbit(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        rows: u32,
        vertices_per_instance: Option<u32>,
    ) {
        if self.recipe.counted {
            pass.draw_indirect(&self.buffer, self.recipe.draw_offset);
        } else if let Some(vertices) = vertices_per_instance {
            pass.draw(0..vertices, 0..rows);
        } else {
            pass.draw(0..rows, 0..1);
        }
    }

    pub(super) fn draw_cells(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.cells);
        pass.set_bind_group(0, &self.cells_group, &[]);
        pass.draw(0..self.recipe.vertices, 0..1);
        self.activity.lock().expect("density activity lock").draws += 1;
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Runtime {
    /// Explicitly read the guard and both bin counts with one 12-byte map.
    /// Capture the current density revision or require a previously observed one.
    pub fn inspect_linked_density_cell(
        &self,
        surface: &LinkedSurface,
        [column, row]: [u32; 2],
        expected_revision: Option<u64>,
    ) -> VizResult<LinkedDensityCell> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let state = surface
            .density
            .as_ref()
            .ok_or_else(|| error("linked projection density was not requested"))?;
        let side = state.recipe.side;
        if column >= side || row >= side {
            return Err(error("linked density cell is outside the projection grid"));
        }
        let revision = state.activity().revision;
        if revision == 0 {
            return Err(error(
                "linked density inspection needs the current submitted revision",
            ));
        }
        if let Some(expected) = expected_revision
            && expected != revision
        {
            return Err(viz_lang_compiler::Diagnostic::new(
                "E_STALE",
                "linked density revision changed",
            )
            .details(serde_json::json!({"expected":expected,"actual":revision})));
        }
        let cell = u64::from(row * side + column) * WORD;
        let [status, all, selected] = self.read_words_ranges(
            &state.buffer,
            &[
                (state.recipe.status_offset, 1),
                (state.recipe.all_offset + cell, 1),
                (state.recipe.selected_offset + cell, 1),
            ],
            |words| [words[0], words[1], words[2]],
        )?;
        state
            .activity
            .lock()
            .expect("density activity lock")
            .inspection_bytes += INSPECTION_BYTES;
        match status {
            0 => {}
            1 => return Err(error("linked density projection guard failed")),
            2 => {
                return Err(error(
                    "linked density needs finite positive normalization spans",
                ));
            }
            _ => return Err(error("invalid linked density guard status")),
        }
        if selected > all || all > surface.vertices {
            return Err(error("invalid linked density cell counts"));
        }
        let normalize = |i| i as f32 / side as f32;
        Ok(LinkedDensityCell {
            column,
            row,
            all,
            selected,
            normalized_min: [normalize(column), normalize(row)],
            normalized_max: [normalize(column + 1), normalize(row + 1)],
            revision,
            bytes: INSPECTION_BYTES,
        })
    }

    #[cfg(test)]
    pub(crate) fn inspect_all_density_for_test(
        &self,
        surface: &LinkedSurface,
    ) -> VizResult<Vec<u32>> {
        self.validate_linked_owner(surface)?;
        let _frame = surface
            .frame
            .lock()
            .map_err(|_| error("linked frame unavailable"))?;
        let state = surface
            .density
            .as_ref()
            .ok_or_else(|| error("linked projection density was not requested"))?;
        self.read_words(
            &state.buffer,
            (state.recipe.bytes / WORD) as usize,
            <[u32]>::to_vec,
        )
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::SelectionBox;
    use viz_lang_compiler::{
        DevicePlan, GpuKernel, LinkedDistribution, LinkedViewOptions, gpu_kernel, parse, verify,
    };

    const SIZE: [u32; 2] = [256, 192];
    const ANGLES: [f32; 2] = [0.6, 0.4];
    const FULL: SelectionBox = SelectionBox {
        min: [-4.; 3],
        max: [4.; 3],
    };
    const A: SelectionBox = SelectionBox {
        min: [-4.; 3],
        max: [-0.5, 4., 4.],
    };
    const B: SelectionBox = SelectionBox {
        min: [0.5, -4., -4.],
        max: [4.; 3],
    };
    const EMPTY: SelectionBox = SelectionBox {
        min: [5.; 3],
        max: [6.; 3],
    };
    const BRUSH: [f32; 4] = [0.25, 0.125, 0.5, 0.75];
    const SLICE: [f32; 2] = [0.25, 0.75];

    fn linked(words: &[u32], expression: &str) -> (GpuKernel, DevicePlan) {
        let source = format!(
            "chart field(x:f64,y:f64,z:f64) {{
                missing reject; compute gpu;
                link {{ projection y, z; histogram x, 16; }}
                scatter3d({expression},y,z);
             }}"
        );
        let program = parse(&source).unwrap();
        let checked = verify(&program).unwrap();
        let kernel = gpu_kernel(&program, &checked.facts, "field").unwrap();
        let plan = kernel.plan(&program["field"], words, 0, true).unwrap();
        (kernel, plan)
    }

    fn oracle(
        points: &[[f32; 3]],
        range: SelectionBox,
        brush: [f32; 4],
        slice: [f32; 2],
    ) -> [Vec<u32>; 2] {
        let mut result = [vec![0; 1024], vec![0; 1024]];
        let inside: Vec<_> = points
            .iter()
            .filter(|point| {
                (0..3).all(|axis| point[axis] >= range.min[axis] && point[axis] <= range.max[axis])
            })
            .collect();
        if inside.is_empty() {
            return result;
        }
        let mut domain: [[f32; 2]; 3] = [[f32::INFINITY, f32::NEG_INFINITY]; 3];
        for point in &inside {
            for axis in 0..3 {
                domain[axis][0] = domain[axis][0].min(point[axis]);
                domain[axis][1] = domain[axis][1].max(point[axis]);
            }
        }
        for [low, high] in &mut domain {
            if *low == *high {
                let pad = (low.abs() * 0.05).max(1.0);
                *low -= pad;
                *high += pad;
            }
        }
        for point in inside {
            let [height, horizontal, vertical] = std::array::from_fn(|axis| {
                let [low, high] = domain[axis];
                ((point[axis] - low) / (high - low)).clamp(0., 1.)
            });
            let column = ((horizontal * 32.).floor() as usize).min(31);
            let row = ((vertical * 32.).floor() as usize).min(31);
            let cell = row * 32 + column;
            result[0][cell] += 1;
            if (brush[0]..=brush[2]).contains(&horizontal)
                && (brush[1]..=brush[3]).contains(&vertical)
                && (slice[0]..=slice[1]).contains(&height)
            {
                result[1][cell] += 1;
            }
        }
        result
    }

    fn compare_planes(runtime: &Runtime, surface: &LinkedSurface, expected: [Vec<u32>; 2]) {
        let words = runtime.inspect_all_density_for_test(surface).unwrap();
        assert_eq!(words.len(), 2054);
        assert_eq!(words[4], 0);
        assert_eq!(words[5], *expected[0].iter().max().unwrap());
        assert_eq!(words[6..1030], expected[0]);
        assert_eq!(words[1030..], expected[1]);
        assert_eq!(
            runtime.linked_stats(surface).unwrap(),
            expected.each_ref().map(|plane| plane.iter().sum::<u32>())
        );
    }

    #[test]
    #[ignore = "requires a native wgpu adapter"]
    fn projection_density_counts_match_independent_oracle() {
        let mut runtime = pollster::block_on(Runtime::new()).unwrap();
        let mut points = [
            [-3., 0., 0.],
            [-2., 0.25, 0.125],
            [-2., 0.5, 0.75],
            [-1., 1., 1.],
            [1., 0., 0.],
            [2., 0.75, 0.25],
            [2., 0.75, 0.25],
            [3., 1., 1.],
        ]
        .repeat(64);
        let singleton = [-2.0, 0.375, 0.625];
        points[0] = singleton;
        let words: Vec<_> = points
            .iter()
            .flat_map(|point| point.map(f32::to_bits))
            .collect();
        let (kernel, plan) = linked(&words, "x");
        let mut options = LinkedViewOptions {
            distribution: LinkedDistribution::Cumulative,
            equal_tail: true,
        };
        let raw = runtime.dispatch(&kernel, &words, None).unwrap();
        let ordinary = runtime
            .render_linked_plan_with_options(&raw, &plan, SIZE, ANGLES, options)
            .unwrap();
        assert!(ordinary.density_recipe().is_none());
        assert!(
            runtime
                .inspect_linked_density_cell(&ordinary, [0, 0], None)
                .is_err()
        );
        let direct = runtime
            .render_linked_plan_with_density(&raw, &plan, SIZE, ANGLES, options)
            .unwrap();
        assert!(!direct.density_recipe().unwrap().counted);
        let point_pixels = runtime.read_linked_rgba(&ordinary).unwrap();
        let density_pixels = runtime.read_linked_rgba(&direct).unwrap();
        let layout = viz_lang_compiler::link_layout(SIZE[0] as f32, SIZE[1] as f32).unwrap();
        for (changed, [x, y, w, h]) in [
            (false, layout.main),
            (true, layout.projection),
            (false, layout.histogram),
        ] {
            let different = (y as usize..(y + h) as usize).any(|y| {
                (x as usize..(x + w) as usize).any(|x| {
                    let pixel = 4 * (y * SIZE[0] as usize + x);
                    point_pixels[pixel..pixel + 4] != density_pixels[pixel..pixel + 4]
                })
            });
            assert_eq!(different, changed, "linked panel [{x}, {y}]");
        }
        runtime.set_linked_selection(&direct, BRUSH, SLICE).unwrap();
        compare_planes(&runtime, &direct, oracle(&points, FULL, BRUSH, SLICE));
        assert!(direct.equal_tail_recipe().is_some());
        assert!(!runtime.linked_cumulative(&direct).unwrap().is_empty());

        let projection = runtime
            .dispatch_linked_projection(&kernel, &plan, &words)
            .unwrap();
        let plain = runtime
            .prepare_linked_compaction_with_source_grid(&projection, SIZE, ANGLES, options, 16)
            .unwrap();
        let mut graph = runtime
            .prepare_linked_compaction_with_density(&projection, SIZE, ANGLES, options, Some(16))
            .unwrap();
        assert_eq!(graph.plan().density_bytes, 8216);
        assert_eq!(
            graph.plan().peak_resident_bytes - plain.plan().peak_resident_bytes,
            8216
        );
        assert!(graph.surface().is_none());
        runtime.select_linked_compaction(&mut graph, A).unwrap();
        let surface = graph.surface().unwrap();
        assert!(surface.density_recipe().unwrap().counted);
        assert!(surface.source_grid_recipe().is_some());
        let initial = surface.density_activity().unwrap();
        assert_eq!(
            (
                initial.full_dispatches,
                initial.brush_dispatches,
                initial.draws,
                initial.clear_bytes
            ),
            (1, 0, 1, 8216)
        );
        assert_eq!(initial.automatic_readback_bytes, 0);
        runtime.set_linked_selection(surface, BRUSH, SLICE).unwrap();
        let selected = surface.density_activity().unwrap();
        assert_eq!(
            (
                selected.full_dispatches,
                selected.brush_dispatches,
                selected.clear_bytes
            ),
            (1, 1, 8216 + 4096)
        );
        let expected = oracle(&points, A, BRUSH, SLICE);
        let early = expected[0].iter().sum::<u32>();
        compare_planes(&runtime, surface, expected.clone());
        let marked = runtime
            .inspect_linked_density_cell(surface, [8, 4], Some(selected.revision))
            .unwrap();
        assert_eq!(
            (marked.all, marked.selected),
            (expected[0][136], expected[1][136])
        );
        assert!(marked.all > 0 && marked.selected == marked.all);
        let image = runtime.read_linked_rgba(surface).unwrap();
        let [left, top, width, height] = layout.projection;
        let cell_pixel = |column: u32, row: u32| {
            let x = (left + (column as f32 + 0.5) * width / 32.) as usize;
            let y = (top + (31.5 - row as f32) * height / 32.) as usize;
            let offset = 4 * (y * SIZE[0] as usize + x);
            [image[offset], image[offset + 1], image[offset + 2]]
        };
        let [red, green, blue] = cell_pixel(8, 4);
        assert!(
            red > green && red > blue,
            "selected cell should be warm: {red}, {green}, {blue}"
        );
        let [red, green, blue] = cell_pixel(0, 0);
        assert!(
            green > red && blue > red,
            "unselected occupied cell should be cool: {red}, {green}, {blue}"
        );
        assert_eq!(marked.normalized_min, [0.25, 0.125]);
        assert_eq!(marked.normalized_max, [9. / 32., 5. / 32.]);
        assert_eq!(marked.bytes, 12);
        assert_eq!(surface.density_activity().unwrap().inspection_bytes, 12);
        assert!(
            runtime
                .inspect_linked_density_cell(surface, [32, 4], None)
                .is_err()
        );
        assert!(
            runtime
                .inspect_linked_density_cell(surface, [8, 4], Some(initial.revision))
                .is_err()
        );
        let foreign = pollster::block_on(Runtime::new()).unwrap();
        assert!(
            foreign
                .inspect_linked_density_cell(surface, [8, 4], None)
                .is_err()
        );

        let before_camera = surface.density_activity().unwrap();
        let grid_before = runtime.read_source_grid_rgba(surface).unwrap();
        runtime.set_linked_camera(surface, [0.5, 0.2]).unwrap();
        runtime.set_linked_source_focus(surface, Some(0)).unwrap();
        let after_camera = surface.density_activity().unwrap();
        assert_eq!(
            after_camera,
            LinkedDensityActivity {
                draws: before_camera.draws + 2,
                ..before_camera
            }
        );
        assert_eq!(runtime.read_source_grid_rgba(surface).unwrap(), grid_before);
        compare_planes(&runtime, surface, expected);

        runtime.select_linked_compaction(&mut graph, B).unwrap();
        let latest = graph.surface().unwrap();
        let expect_b = oracle(&points, B, BRUSH, SLICE);
        assert_eq!(expect_b[0].iter().sum::<u32>(), early);
        compare_planes(&runtime, latest, expect_b);
        assert!(
            runtime
                .inspect_linked_density_cell(latest, [8, 4], Some(selected.revision))
                .is_err()
        );
        runtime.select_linked_compaction(&mut graph, EMPTY).unwrap();
        compare_planes(
            &runtime,
            graph.surface().unwrap(),
            oracle(&points, EMPTY, BRUSH, SLICE),
        );
        runtime
            .set_linked_selection(graph.surface().unwrap(), [0., 0., 1., 1.], [0., 1.])
            .unwrap();
        assert_eq!(
            runtime
                .inspect_linked_density_cell(graph.surface().unwrap(), [8, 4], None)
                .unwrap()
                .all,
            0
        );
        let exact = SelectionBox {
            min: singleton,
            max: singleton,
        };
        runtime.select_linked_compaction(&mut graph, exact).unwrap();
        let only = graph.surface().unwrap();
        compare_planes(
            &runtime,
            only,
            oracle(&points, exact, [0., 0., 1., 1.], [0., 1.]),
        );
        let center = runtime
            .inspect_linked_density_cell(only, [16, 16], None)
            .unwrap();
        assert_eq!((center.all, center.selected), (1, 1));

        let invalid_words: Vec<_> = [[-1.0f32, 0., 0.], [1., 1., 1.]]
            .iter()
            .flat_map(|point| point.map(f32::to_bits))
            .collect();
        let (kernel, plan) = linked(&invalid_words, "sqrt(x)");
        let invalid = runtime
            .dispatch_linked_projection(&kernel, &plan, &invalid_words)
            .unwrap();
        options.equal_tail = false;
        let mut graph = runtime
            .prepare_linked_compaction_with_density(&invalid, SIZE, ANGLES, options, None)
            .unwrap();
        runtime.select_linked_compaction(&mut graph, FULL).unwrap();
        let failed = graph.surface().unwrap();
        assert_eq!(runtime.inspect_all_density_for_test(failed).unwrap()[4], 1);
        assert!(
            runtime
                .inspect_linked_density_cell(failed, [0, 0], None)
                .is_err()
        );
        assert_eq!(failed.density_activity().unwrap().inspection_bytes, 12);

        let positions: [[f32; 4]; 2] = [[-3e38, 0., 0., 1.], [3e38, 1., 1., 1.]];
        let raw_words: Vec<_> = positions
            .iter()
            .flat_map(|point| point.map(f32::to_bits))
            .collect();
        let raw = runtime
            .projection_from_upload(runtime.upload(&raw_words, 4).unwrap())
            .unwrap();
        let (_, plan) = linked(&invalid_words, "x");
        let overflow = runtime
            .render_linked_plan_with_density(&raw, &plan, SIZE, ANGLES, options)
            .unwrap();
        assert_eq!(
            runtime.inspect_all_density_for_test(&overflow).unwrap()[4],
            2
        );
        let error = runtime
            .inspect_linked_density_cell(&overflow, [0, 0], None)
            .unwrap_err();
        assert!(error.message.contains("normalization spans"));

        // A finite span entirely above 1e30 must still begin at bin zero.
        // The same is true below -1e30. Project y,z onto the cell plane.
        for sign in [1.0f32, -1.0] {
            let wide = [[0., sign * 2e32, 0., 1.], [1., sign * 3e32, 1., 1.]];
            let input = runtime
                .projection_from_upload(runtime.upload(bytemuck::cast_slice(&wide), 4).unwrap())
                .unwrap();
            let view = runtime
                .render_linked_plan_with_density(&input, &plan, SIZE, ANGLES, options)
                .unwrap();
            for cell in if sign > 0. {
                [[0, 0], [31, 31]]
            } else {
                [[31, 0], [0, 31]]
            } {
                assert_eq!(
                    runtime
                        .inspect_linked_density_cell(&view, cell, None)
                        .unwrap()
                        .all,
                    1
                );
            }
        }

        // A raw upload can change even though its capacity and buffer handle
        // match. The next brush command refreshes both planes for that input.
        let stable: [[f32; 4]; 2] = [[0., 0., 0., 1.], [1., 1., 1., 1.]];
        let words: Vec<_> = stable
            .iter()
            .flat_map(|point| point.map(f32::to_bits))
            .collect();
        let raw = runtime
            .projection_from_upload(runtime.upload(&words, 4).unwrap())
            .unwrap();
        let mutable = runtime
            .render_linked_plan_with_density(&raw, &plan, SIZE, ANGLES, options)
            .unwrap();
        let next: [[f32; 4]; 2] = [[0., 0.5, 0.5, 1.], [1., 1., 1., 1.]];
        runtime
            .queue_handle()
            .write_buffer(&raw.buffer, 0, bytemuck::cast_slice(&next));
        runtime
            .set_linked_selection(&mutable, [0., 0., 1., 1.], [0., 1.])
            .unwrap();
        assert_eq!(mutable.density_activity().unwrap().full_dispatches, 2);
        assert_eq!(mutable.density_activity().unwrap().brush_dispatches, 0);
        assert_eq!(
            runtime
                .inspect_linked_density_cell(&mutable, [16, 16], None)
                .unwrap()
                .all,
            1
        );
    }
}
