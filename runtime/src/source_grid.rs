//! A second resident view in projection input order.
use crate::{error, linked::LinkedInput};
use std::sync::atomic::{AtomicU32, Ordering};
use viz_lang_compiler::{LinkedProgram, LinkedSourceGridRecipe, VizResult};
use wgpu::util::DeviceExt;

/// A rectangular view in which each texel is one projected input ordinal.
/// Storage for the two ordinal maps is reported by the compaction plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkedSourceGridPlan {
    pub size: [u32; 2],
    pub settings_bytes: u64,
    pub color_bytes: u64,
}

impl LinkedSourceGridPlan {
    pub(crate) fn new(rows: usize, columns: u32, limit: u32) -> VizResult<Self> {
        let rows = u32::try_from(rows).map_err(|_| error("source grid exceeds row limits"))?;
        if columns == 0 || rows == 0 || !rows.is_multiple_of(columns) {
            return Err(error(
                "source grid columns must divide the projected row count",
            ));
        }
        let height = rows / columns;
        if columns.max(height) > limit {
            return Err(error("source grid exceeds the device texture dimensions"));
        }
        Ok(Self {
            size: [columns, height],
            settings_bytes: LinkedProgram::SOURCE_GRID_SETTINGS_BYTES,
            color_bytes: u64::from(rows) * LinkedProgram::SOURCE_GRID_CELL_BYTES,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct GridInput<'a> {
    pub plan: LinkedSourceGridPlan,
    pub index: &'a wgpu::Buffer,
}

pub(crate) struct SourceGrid {
    pub recipe: LinkedSourceGridRecipe,
    pub color: wgpu::Texture,
    view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    focus: wgpu::RenderPipeline,
    focus_bindings: wgpu::BindGroup,
    settings: wgpu::Buffer,
    ordinal: AtomicU32,
}

impl SourceGrid {
    pub fn new(
        device: &wgpu::Device,
        recipe: LinkedSourceGridRecipe,
        (pipeline, focus): (wgpu::RenderPipeline, wgpu::RenderPipeline),
        sparse: bool,
        input: &LinkedInput<'_>,
        view: &wgpu::Buffer,
        grid: GridInput<'_>,
    ) -> VizResult<Self> {
        let counted = input
            .counted
            .as_ref()
            .ok_or_else(|| error("source grid needs compacted positions"))?;
        let [width, height] = grid.plan.size;
        let settings = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("linked source grid shape"),
            contents: bytemuck::cast_slice(&[width, height, 0, u32::from(sparse)]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut entries = Vec::with_capacity(recipe.bindings.len());
        for &(binding, name) in recipe.bindings {
            let buffer = match name {
                "rows" => input.rows,
                "domain" => input.domain,
                "view" => view,
                "count" => counted.count,
                "sourceIndex" => grid.index,
                "sourceGridSettings" => &settings,
                _ => return Err(error("unrecognized source grid binding")),
            };
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            });
        }
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked source grid resources"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let focus_bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("linked source focus resources"),
            layout: &focus.get_bind_group_layout(0),
            entries: &entries,
        });
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("linked source grid"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        Ok(Self {
            recipe,
            pipeline,
            bindings,
            focus,
            focus_bindings,
            settings,
            ordinal: AtomicU32::new(0),
            view: color.create_view(&Default::default()),
            color,
        })
    }

    // The surface frame lock serializes updates, uploads and draw submission.
    // Compact selection replacement has exclusive access to the whole graph.
    pub fn set_focus(&self, queue: &wgpu::Queue, encoded: u32) -> bool {
        if self.ordinal.swap(encoded, Ordering::Relaxed) == encoded {
            return false;
        }
        queue.write_buffer(
            &self.settings,
            self.recipe.focus_offset,
            bytemuck::bytes_of(&encoded),
        );
        true
    }

    pub fn draw_focus(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.ordinal.load(Ordering::Relaxed) != 0 {
            pass.set_pipeline(&self.focus);
            pass.set_bind_group(0, &self.focus_bindings, &[]);
            pass.draw(
                0..self.recipe.focus_vertices,
                0..self.recipe.focus_instances,
            );
        }
    }

    pub fn encode(&self, enc: &mut wgpu::CommandEncoder) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("linked source grid redraw"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.draw(0..self.recipe.vertices, 0..1);
    }
}
