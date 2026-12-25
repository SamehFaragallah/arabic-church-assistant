use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    Background, Color, Gradient, Rectangle, Transformation, Vector,
};
use crate::graphics::{Image, Text};
use crate::quad;
use crate::text;

#[derive(Debug)]
pub struct Engine {
    text_pipeline: text::Pipeline,

    #[cfg(feature = "image")]
    pub(crate) raster_pipeline: crate::raster::Pipeline,
    #[cfg(feature = "svg")]
    pub(crate) vector_pipeline: crate::vector::Pipeline,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            text_pipeline: text::Pipeline::new(),
            #[cfg(feature = "image")]
            raster_pipeline: crate::raster::Pipeline::new(),
            #[cfg(feature = "svg")]
            vector_pipeline: crate::vector::Pipeline::new(),
        }
    }

    pub fn draw_quad(
        &mut self,
        quad: &Quad,
        background: &Background,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        // (our change)
        let quad = &on_points(quad, transformation);
        let physical_bounds = quad.bounds * transformation;

        // (our change: first, and also when only the shadow reaches this part)
        draw_shadow(quad, transformation, pixels, clip_bounds);

        let Some(crop) =
            text::Crop::of(clip_bounds, physical_bounds.expand(1.0))
        else {
            return;
        };

        // Make sure the border radius is not larger than the bounds
        let most = quad.bounds.width.min(quad.bounds.height) / 2.0;
        let radii = <[f32; 4]>::from(quad.border.radius)
            .map(|radius| radius.min(most));
        let scale = transformation.scale_factor();

        let ground = match background {
            Background::Color(color) => *color,
            Background::Gradient(Gradient::Linear(linear)) => {
                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);
                let shader = {
                    let (start, end) =
                        linear.angle.to_distance(&quad.bounds);

                    let stops: Vec<tiny_skia::GradientStop> = linear
                        .stops
                        .into_iter()
                        .flatten()
                        .map(|stop| {
                            tiny_skia::GradientStop::new(
                                stop.offset,
                                tiny_skia::Color::from_rgba(
                                    stop.color.b,
                                    stop.color.g,
                                    stop.color.r,
                                    stop.color.a,
                                )
                                .expect("Create color"),
                            )
                        })
                        .collect();

                    tiny_skia::LinearGradient::new(
                        tiny_skia::Point {
                            x: start.x,
                            y: start.y,
                        },
                        tiny_skia::Point { x: end.x, y: end.y },
                        if stops.is_empty() {
                            vec![tiny_skia::GradientStop::new(
                                0.0,
                                tiny_skia::Color::BLACK,
                            )]
                        } else {
                            stops
                        },
                        tiny_skia::SpreadMode::Pad,
                        tiny_skia::Transform::identity(),
                    )
                    .expect("Create linear gradient")
                };

                pixels.fill_path(
                    &rounded_rectangle(quad.bounds, radii),
                    &tiny_skia::Paint {
                        shader,
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    tiny_skia::FillRule::EvenOdd,
                    into_transform(transformation),
                    clip_mask,
                );

                Color::TRANSPARENT
            }
        };

        // (our change: the ground, the outline and the corners put on the window directly)
        quad::Box {
            bounds: physical_bounds,
            radii: radii.map(|radius| radius * scale),
            ground,
            outline: quad.border.color,
            thick: quad.border.width.min(most) * scale,
        }
        .draw(pixels, crop);
    }

    /// (our change) Every text is cut at its own edge as well as at its layer's, point for point (`text::Crop`). The
    /// original did not look at a raw text's own edge at all, though every text of the program's own is one (`Para`): a
    /// line too long for its box ran out of it, over what stood beside it, and what it left there stayed on the window
    /// (23 Dec 2026, a laptop: the set prayers in Settings, white dots over the tabs on the left).
    pub fn draw_text(
        &mut self,
        text: &Text,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
    ) {
        match text {
            Text::Paragraph {
                paragraph,
                position,
                color,
                clip_bounds: own,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;

                if let Some(crop) =
                    text::Crop::of(clip_bounds, *own * transformation)
                {
                    self.text_pipeline.draw_paragraph(
                        paragraph,
                        *position,
                        *color,
                        pixels,
                        crop,
                        transformation,
                    );
                }
            }
            Text::Editor {
                editor,
                position,
                color,
                clip_bounds: own,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;

                if let Some(crop) =
                    text::Crop::of(clip_bounds, *own * transformation)
                {
                    self.text_pipeline.draw_editor(
                        editor,
                        *position,
                        *color,
                        pixels,
                        crop,
                        transformation,
                    );
                }
            }
            Text::Cached {
                content,
                bounds,
                color,
                size,
                line_height,
                font,
                align_x,
                align_y,
                shaping,
                clip_bounds: own,
            } => {
                if let Some(crop) =
                    text::Crop::of(clip_bounds, *own * transformation)
                {
                    self.text_pipeline.draw_cached(
                        content,
                        *bounds,
                        *color,
                        *size,
                        *line_height,
                        *font,
                        *align_x,
                        *align_y,
                        *shaping,
                        pixels,
                        crop,
                        transformation,
                    );
                }
            }
            Text::Raw {
                raw,
                transformation: local_transformation,
            } => {
                let Some(buffer) = raw.buffer.upgrade() else {
                    return;
                };

                let transformation = transformation * *local_transformation;

                if let Some(crop) = text::Crop::of(
                    clip_bounds,
                    raw.clip_bounds * transformation,
                ) {
                    self.text_pipeline.draw_raw(
                        &buffer,
                        raw.position,
                        raw.color,
                        pixels,
                        crop,
                        transformation,
                    );
                }
            }
        }
    }

    pub fn draw_primitive(
        &mut self,
        primitive: &Primitive,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        match primitive {
            Primitive::Fill { path, paint, rule } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x(),
                        y: bounds.y(),
                        width: bounds.width(),
                        height: bounds.height(),
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.fill_path(
                    path,
                    paint,
                    *rule,
                    into_transform(transformation),
                    clip_mask,
                );
            }
            Primitive::Stroke {
                path,
                paint,
                stroke,
            } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x() - stroke.width / 2.0,
                        y: bounds.y() - stroke.width / 2.0,
                        width: bounds.width() + stroke.width,
                        height: bounds.height() + stroke.width,
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.stroke_path(
                    path,
                    paint,
                    stroke,
                    into_transform(transformation),
                    clip_mask,
                );
            }
        }
    }

    pub fn draw_image(
        &mut self,
        image: &Image,
        _transformation: Transformation,
        _pixels: &mut tiny_skia::PixmapMut<'_>,
        _clip_mask: &mut tiny_skia::Mask,
        _clip_bounds: Rectangle,
    ) {
        match image {
            // (our change) A picture is cut at its own edge, with its corners rounded, on whole points: as on the graphics
            // card (vendor/iced_wgpu/src/shader/image.wgsl). The original drew all of it, square: a picture that covers
            // its box ran out of it.
            #[cfg(feature = "image")]
            Image::Raster {
                image,
                bounds,
                clip_bounds: own,
            } => {
                let (place, edge) =
                    (*bounds * _transformation, *own * _transformation);
                let Some(part) = place.intersection(&edge) else {
                    return;
                };
                let snapped = |r: Rectangle| {
                    let (x, y) = (r.x.round(), r.y.round());

                    Rectangle {
                        x,
                        y,
                        width: ((r.x + r.width).round() - x).max(1.0),
                        height: ((r.y + r.height).round() - y).max(1.0),
                    }
                };
                let (seen, edge) = if image.snap {
                    (snapped(part), snapped(edge))
                } else {
                    (part, edge)
                };

                if !_clip_bounds.intersects(&seen) {
                    return;
                }

                // (the whole picture, moved and stretched as the part of it that is seen was)
                let (wide, high) =
                    (seen.width / part.width, seen.height / part.height);
                let place = Rectangle {
                    x: seen.x + (place.x - part.x) * wide,
                    y: seen.y + (place.y - part.y) * high,
                    width: place.width * wide,
                    height: place.height * high,
                };

                // (a corner is round where the picture reaches its edge's)
                let most = edge.width.min(edge.height) / 2.0;
                let scale = _transformation.scale_factor();
                let [top_left, top_right, bottom_right, bottom_left] =
                    <[f32; 4]>::from(image.border_radius)
                        .map(|radius| (radius * scale).min(most));
                let near = |a: f32, b: f32| (a - b).abs() < 0.5;
                let (left, top) = (near(seen.x, edge.x), near(seen.y, edge.y));
                let (right, bottom) = (
                    near(seen.x + seen.width, edge.x + edge.width),
                    near(seen.y + seen.height, edge.y + edge.height),
                );
                let corner =
                    |at: bool, radius: f32| if at { radius } else { 0.0 };
                let corners = [
                    corner(left && top, top_left),
                    corner(right && top, top_right),
                    corner(right && bottom, bottom_right),
                    corner(left && bottom, bottom_left),
                ];

                let radians = f32::from(image.rotation);
                let center = place.center();
                let turned = if radians == 0.0 {
                    tiny_skia::Transform::identity()
                } else {
                    tiny_skia::Transform::from_rotate_at(
                        radians.to_degrees(),
                        center.x,
                        center.y,
                    )
                };
                let clip_mask = (radians != 0.0
                    || !seen.is_within(&_clip_bounds))
                .then_some(_clip_mask as &_);

                // (our change) most pictures: put on the window directly
                if radians == 0.0
                    && corners == [0.0; 4]
                    && image.opacity == 1.0
                {
                    let Some(seen) = seen.intersection(&_clip_bounds) else {
                        return;
                    };

                    if self.raster_pipeline.blit(
                        &image.handle,
                        image.filter_method,
                        place,
                        seen,
                        _pixels,
                    ) {
                        return;
                    }
                }

                self.raster_pipeline.draw(
                    &image.handle,
                    image.filter_method,
                    place,
                    &rounded_rectangle(seen, corners),
                    corners != [0.0; 4],
                    image.opacity,
                    _pixels,
                    turned,
                    clip_mask,
                );
            }
            #[cfg(feature = "svg")]
            Image::Vector {
                svg,
                bounds,
                clip_bounds: own,
            } => {
                let Some(crop) =
                    text::Crop::of(_clip_bounds, *own * _transformation)
                else {
                    return;
                };

                self.vector_pipeline.draw(
                    &svg.handle,
                    svg.color,
                    *bounds * _transformation,
                    svg.opacity,
                    _pixels,
                    crop,
                );
            }
            #[cfg(not(feature = "image"))]
            Image::Raster { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
            #[cfg(not(feature = "svg"))]
            Image::Vector { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
        }
    }

    pub fn trim(&mut self) {
        self.text_pipeline.trim_cache();

        #[cfg(feature = "image")]
        self.raster_pipeline.trim_cache();

        #[cfg(feature = "svg")]
        self.vector_pipeline.trim_cache();
    }
}

pub fn into_color(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(color.b, color.g, color.r, color.a)
        .expect("Convert color from iced to tiny_skia")
}

fn into_transform(transformation: Transformation) -> tiny_skia::Transform {
    let translation = transformation.translation();

    tiny_skia::Transform {
        sx: transformation.scale_factor(),
        kx: 0.0,
        ky: 0.0,
        sy: transformation.scale_factor(),
        tx: translation.x,
        ty: translation.y,
    }
}

fn rounded_rectangle(
    bounds: Rectangle,
    border_radius: [f32; 4],
) -> tiny_skia::Path {
    let [top_left, top_right, bottom_right, bottom_left] = border_radius;

    if top_left == 0.0
        && top_right == 0.0
        && bottom_right == 0.0
        && bottom_left == 0.0
    {
        return tiny_skia::PathBuilder::from_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .expect("Build quad rectangle"),
        );
    }

    if top_left == top_right
        && top_left == bottom_right
        && top_left == bottom_left
        && top_left == bounds.width / 2.0
        && top_left == bounds.height / 2.0
    {
        return tiny_skia::PathBuilder::from_circle(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
            top_left,
        )
        .expect("Build circle path");
    }

    let mut builder = tiny_skia::PathBuilder::new();

    builder.move_to(bounds.x + top_left, bounds.y);
    builder.line_to(bounds.x + bounds.width - top_right, bounds.y);

    if top_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width - top_right,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y + top_right,
            top_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bounds.width,
        bounds.y + bounds.height - bottom_right,
    );

    if bottom_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width,
            bounds.y + bounds.height - bottom_right,
            bounds.x + bounds.width - bottom_right,
            bounds.y + bounds.height,
            bottom_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bottom_left,
        bounds.y + bounds.height,
    );

    if bottom_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bottom_left,
            bounds.y + bounds.height,
            bounds.x,
            bounds.y + bounds.height - bottom_left,
            bottom_left,
        );
    }

    maybe_line_to(&mut builder, bounds.x, bounds.y + top_left);

    if top_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x,
            bounds.y + top_left,
            bounds.x + top_left,
            bounds.y,
            top_left,
        );
    }

    builder.finish().expect("Build rounded rectangle path")
}

fn maybe_line_to(path: &mut tiny_skia::PathBuilder, x: f32, y: f32) {
    if path.last_point() != Some(tiny_skia::Point { x, y }) {
        path.line_to(x, y);
    }
}

fn arc_to(
    path: &mut tiny_skia::PathBuilder,
    x_from: f32,
    y_from: f32,
    x_to: f32,
    y_to: f32,
    radius: f32,
) {
    let svg_arc = kurbo::SvgArc {
        from: kurbo::Point::new(f64::from(x_from), f64::from(y_from)),
        to: kurbo::Point::new(f64::from(x_to), f64::from(y_to)),
        radii: kurbo::Vec2::new(f64::from(radius), f64::from(radius)),
        x_rotation: 0.0,
        large_arc: false,
        sweep: true,
    };

    match kurbo::Arc::from_svg_arc(&svg_arc) {
        Some(arc) => {
            arc.to_cubic_beziers(0.1, |p1, p2, p| {
                path.cubic_to(
                    p1.x as f32,
                    p1.y as f32,
                    p2.x as f32,
                    p2.y as f32,
                    p.x as f32,
                    p.y as f32,
                );
            });
        }
        None => {
            path.line_to(x_to, y_to);
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);

    x * x * (3.0 - 2.0 * x)
}

fn rounded_box_sdf(
    to_center: Vector,
    size: tiny_skia::Size,
    radii: &[f32],
) -> f32 {
    let radius = match (to_center.x > 0.0, to_center.y > 0.0) {
        (true, true) => radii[2],
        (true, false) => radii[1],
        (false, true) => radii[3],
        (false, false) => radii[0],
    };

    let x = (to_center.x.abs() - size.width() + radius).max(0.0);
    let y = (to_center.y.abs() - size.height() + radius).max(0.0);

    (x.powf(2.0) + y.powf(2.0)).sqrt() - radius
}

// (our change) What the mask shows now: the same again is not worked out again (it is as large as the window, and was
// cleared and filled for every text that reached out of its layer).
thread_local! {
    static MASKED: std::cell::Cell<Option<Rectangle>> = const { std::cell::Cell::new(None) };
}

/// (our change) Called before each drawing: its mask may be another window's, or a new one.
pub fn forget_clip_mask() {
    MASKED.set(None);
}

pub fn adjust_clip_mask(clip_mask: &mut tiny_skia::Mask, bounds: Rectangle) {
    if MASKED.replace(Some(bounds)) == Some(bounds) {
        return;
    }

    clip_mask.clear();

    let path = {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.push_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .unwrap(),
        );

        builder.finish().unwrap()
    };

    clip_mask.fill_path(
        &path,
        tiny_skia::FillRule::EvenOdd,
        false,
        tiny_skia::Transform::default(),
    );
}

/// (our change) The box and its outline on whole points of the screen, as vendor/iced_wgpu's shaders do it
/// (src/shader/quad.wgsl): an outline is rounded down, never under one point, and a line of 1 px or less is always as
/// thick as that.
fn on_points(quad: &Quad, transformation: Transformation) -> Quad {
    let scale = transformation.scale_factor();
    let whole = |w: f32| {
        if w > 0.0 { (w + 0.01).floor().max(1.0) } else { 0.0 }
    };
    let mut quad = *quad;

    if scale > 0.0 {
        quad.border.width = whole(quad.border.width * scale) / scale;

        if quad.snap {
            let b = quad.bounds * transformation;
            let round = |v: f32| (v + 0.001).round();
            let (x, y) = (round(b.x), round(b.y));
            let long = |unit: f32, from: f32, size: f32, at: f32| {
                if unit <= 1.001 { whole(size) } else { round(from + size) - at }
            };

            quad.bounds = Rectangle {
                x,
                y,
                width: long(quad.bounds.width, b.x, b.width, x),
                height: long(quad.bounds.height, b.y, b.height, y),
            } * transformation.inverse();
        }
    }

    quad
}

/// (our change) A box's shadow, only the points of it inside `clip_bounds` and outside the box, as vendor/iced_wgpu's
/// shader draws it. The original drew all of it each time any part of the box was drawn again, over everything: with a
/// countdown in the welcome's window the page under it went black, and each time cost the whole shadow's points.
fn draw_shadow(
    quad: &Quad,
    transformation: Transformation,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip_bounds: Rectangle,
) {
    let shadow = quad.shadow;

    if shadow.color.a <= 0.0 {
        return;
    }

    let scale = transformation.scale_factor();
    let bounds = quad.bounds * transformation;
    let blur = shadow.blur_radius * scale;
    let (left, top) = (
        bounds.x + shadow.offset.x * scale,
        bounds.y + shadow.offset.y * scale,
    );

    // The points in the part drawn (its edges rounded as the ground under it is filled), and that the shadow reaches
    let first = |edge: f32, reach: f32| (edge + 0.5).floor().max(reach.floor()).max(0.0) as u32;
    let last = |edge: f32, reach: f32, most: u32| {
        ((edge + 0.5).floor().min(reach.ceil()).max(0.0) as u32).min(most)
    };
    let (x0, y0) = (first(clip_bounds.x, left - blur), first(clip_bounds.y, top - blur));
    let (x1, y1) = (
        last(clip_bounds.x + clip_bounds.width, left + bounds.width + blur, pixels.width()),
        last(clip_bounds.y + clip_bounds.height, top + bounds.height + blur, pixels.height()),
    );

    if x1 <= x0 || y1 <= y0 {
        return;
    }

    let Some(half) = tiny_skia::Size::from_wh(bounds.width / 2.0, bounds.height / 2.0) else {
        return;
    };
    let radii: Vec<f32> = <[f32; 4]>::from(quad.border.radius)
        .into_iter()
        .map(|radius| radius.min(quad.bounds.width / 2.0).min(quad.bounds.height / 2.0) * scale)
        .collect();
    // Under the box itself nothing: what lies inside its corners is covered by it
    let corner = radii.iter().copied().fold(0.0, f32::max) + 1.0;
    let (in_x0, in_x1) = (bounds.x + 1.0, bounds.x + bounds.width - 1.0);
    let (in_y0, in_y1) = (bounds.y + corner, bounds.y + bounds.height - corner);
    let color = into_color(shadow.color);
    let none = tiny_skia::Color::TRANSPARENT.to_color_u8().premultiply();

    let (width, height) = (x1 - x0, y1 - y0);
    let mut colors = Vec::with_capacity(width as usize * height as usize);

    for y in y0..y1 {
        let y = y as f32;

        for x in x0..x1 {
            let x = x as f32;

            if x > in_x0 && x < in_x1 && y > in_y0 && y < in_y1 {
                colors.push(none);
                continue;
            }

            let distance = rounded_box_sdf(
                Vector::new(x - left - half.width(), y - top - half.height()),
                half,
                &radii,
            )
            .max(0.0);
            let mut color = color;
            color.apply_opacity(1.0 - smoothstep(-blur, blur, distance));

            colors.push(color.to_color_u8().premultiply());
        }
    }

    if let Some(pixmap) = tiny_skia::IntSize::from_wh(width, height)
        .and_then(|size| tiny_skia::Pixmap::from_vec(bytemuck::cast_vec(colors), size))
    {
        pixels.draw_pixmap(
            x0 as i32,
            y0 as i32,
            pixmap.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::default(),
            None,
        );
    }
}
