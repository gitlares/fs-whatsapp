//! Frost the header and composer in one packed pass. Metal's drawable is never
//! read back. A small render target and the existing egui textures suffice.
use eframe::egui_wgpu::{self, RenderState, ScreenDescriptor};
use egui::{Rect, Shape};
use std::sync::Arc;
use wgpu::util::DeviceExt;

enum Surface {
    Header(f32),
    Composer,
    #[cfg(any(not(feature = "swift"), test, feature = "demo"))]
    Gallery,
}

#[cfg(any(not(feature = "swift"), test, feature = "demo"))]
pub(super) fn gallery(rect: Rect) -> Shape {
    Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(Surface::Gallery),
    })
}

pub(super) fn composer(rect: Rect) -> Shape {
    Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(Surface::Composer),
    })
}

pub(super) fn enabled(ctx: &egui::Context) -> bool {
    ctx.plugin_opt::<Glass>().is_some()
}

pub(super) fn shape(rect: Rect, fade: f32) -> Shape {
    Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(Surface::Header(fade)),
    })
}

pub fn install(ctx: &egui::Context, state: &RenderState) {
    ctx.add_plugin(Glass {
        state: state.clone(),
        pipeline: None,
        strip: None,
    });
}

struct Glass {
    state: RenderState,
    pipeline: Option<wgpu::RenderPipeline>,
    strip: Option<Strip>,
}

struct Strip {
    size: [u32; 2],
    params: [f32; 4],
    view: wgpu::TextureView,
    bindings: wgpu::BindGroup,
}

impl Strip {
    fn new(
        state: &RenderState,
        pipeline: &wgpu::RenderPipeline,
        size: [u32; 2],
        params: [f32; 4],
    ) -> Self {
        let device = &state.device;
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Chat glass"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: state.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Glass regions"),
            contents: params.map(f32::to_ne_bytes).as_flattened(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Chat glass"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        Self {
            size,
            params,
            view,
            bindings,
        }
    }
}

fn pipeline(state: &RenderState) -> wgpu::RenderPipeline {
    let shader = state
        .device
        .create_shader_module(wgpu::include_wgsl!("glass.wgsl"));
    state
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Frosted chat"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("frost"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: state.target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

struct Paint(wgpu::RenderPipeline, wgpu::BindGroup, u32);

impl egui_wgpu::CallbackTrait for Paint {
    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, &self.1, &[]);
        pass.draw(self.2..self.2 + 3, 0..1);
    }
}

impl egui::Plugin for Glass {
    fn debug_name(&self) -> &'static str {
        "Metal chat glass"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let mut header = None;
        let mut composer = None;
        #[cfg(any(not(feature = "swift"), test, feature = "demo"))]
        let mut gallery = None;
        for (i, s) in output.shapes.iter_mut().enumerate() {
            let Shape::Callback(cb) = &s.shape else {
                continue;
            };
            let Some(surface) = cb.callback.downcast_ref::<Surface>() else {
                continue;
            };
            let rect = cb.rect;
            if rect.is_positive() && rect.is_finite() {
                match surface {
                    Surface::Header(fade) => header = Some((i, rect, *fade)),
                    Surface::Composer => composer = Some((i, rect)),
                    #[cfg(any(not(feature = "swift"), test, feature = "demo"))]
                    Surface::Gallery => gallery = Some((i, rect)),
                }
            }
            s.shape = Shape::Noop;
        }
        // The opaque viewer covers the chat. Reuse its field slot and
        // include the viewer photo in the scene replayed for the glass.
        #[cfg(any(not(feature = "swift"), test, feature = "demo"))]
        if gallery.is_some() {
            header = None;
            composer = gallery;
        }
        if header.is_none() && composer.is_none() {
            self.strip = None;
            return;
        }
        // The blur needs no Retina detail. Two points per texel keep both
        // surfaces smaller than the old one-point header at normal heights.
        let top = header.map_or(egui::Vec2::ZERO, |(_, r, _)| r.size());
        let field = composer.map_or(egui::Vec2::ZERO, |(_, r)| r.size());
        let (size, split) = atlas_size(top, field);
        let fade = header.map_or(1.0, |(_, rect, fade)| {
            (fade / rect.height()).clamp(0.001, 1.0)
        });
        let params = [split, fade, field.x, field.y];
        let state = &self.state;
        if size
            .iter()
            .any(|&s| s > state.device.limits().max_texture_dimension_2d)
        {
            return;
        }

        // Both areas use the same scene, before any glass or its controls.
        let end = header
            .map_or(output.shapes.len(), |(i, _, _)| i)
            .min(composer.map_or(output.shapes.len(), |(i, _)| i));
        let mut shapes = Vec::new();
        let mut replay = |region: Rect, y: f32| {
            let offset = egui::vec2(0.0, y) - region.min.to_vec2();
            for s in &output.shapes[..end] {
                let clip = s.clip_rect.intersect(region);
                if !clip.is_positive()
                    || matches!(s.shape, Shape::Callback(_))
                    || !clip.intersects(s.shape.visual_bounding_rect())
                {
                    continue;
                }
                let mut shape = s.shape.clone();
                shape.translate(offset);
                shapes.push(egui::epaint::ClippedShape {
                    transform_after_tessellation: s.transform_after_tessellation,
                    clip_rect: clip.translate(offset),
                    shape,
                });
            }
        };
        if let Some((_, rect, _)) = header {
            replay(rect, 0.0);
        }
        if let Some((_, pill)) = composer {
            replay(pill, split * 2.0);
        }
        let mut jobs = ctx.tessellate(shapes, output.pixels_per_point);
        jobs.retain(|j| matches!(j.primitive, egui::epaint::Primitive::Mesh(_)));
        if jobs.is_empty() {
            return;
        }

        let pipeline = self.pipeline.get_or_insert_with(|| pipeline(state));
        if self
            .strip
            .as_ref()
            .is_none_or(|s| s.size != size || s.params != params)
        {
            self.strip = Some(Strip::new(state, pipeline, size, params));
        }
        let strip = self.strip.as_ref().unwrap();
        let screen = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point: 0.5,
        };
        let mut renderer = state.renderer.write();
        // Upload once, before either pass. eframe still frees textures after presentation.
        for (id, updates) in output.textures_delta.set.drain() {
            for update in updates {
                renderer.update_texture(&state.device, &state.queue, id, &update);
            }
        }
        let mut encoder = state.device.create_command_encoder(&Default::default());
        let commands =
            renderer.update_buffers(&state.device, &state.queue, &mut encoder, &jobs, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Chat under glass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &strip.view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        state
            .queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        let paint = |rect, first| {
            Shape::Callback(egui_wgpu::Callback::new_paint_callback(
                rect,
                Paint(pipeline.clone(), strip.bindings.clone(), first),
            ))
        };
        if let Some((index, rect, _)) = header {
            output.shapes[index].shape = paint(rect, 0);
        }
        if let Some((i, pill)) = composer {
            output.shapes[i].shape = paint(pill, 3);
        }
    }
}

fn atlas_size(top: egui::Vec2, field: egui::Vec2) -> ([u32; 2], f32) {
    let split = (top.y * 0.5).ceil();
    (
        [
            (top.x.max(field.x) * 0.5).ceil() as u32,
            (split + (field.y * 0.5).ceil()) as u32,
        ],
        split,
    )
}

#[test]
fn composer_can_use_the_atlas_without_a_header() {
    let field = egui::vec2(901.0, 43.0);
    assert_eq!(atlas_size(egui::Vec2::ZERO, field), ([451, 22], 0.0));
    assert_eq!(
        atlas_size(egui::vec2(917.0, 73.0), field),
        ([459, 59], 37.0)
    );
}
