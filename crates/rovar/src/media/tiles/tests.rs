use super::*;

fn picture() -> (Asset, Projection, Arc<usvg::Tree>) {
    let bytes = br##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="360">
        <rect width="360" height="360" fill="#036"/>
    </svg>"##;
    let svg = Arc::new(crate::media::parse_svg(bytes).unwrap());
    let file = File::deferred(
        "test.svg".into(),
        Arc::new(crate::media::Source::Imported(bytes.as_slice().into())),
        String::new(),
        [360, 360],
    );
    let projection = Projection {
        file: Arc::downgrade(&file),
        angle: 0.,
        area: Rect {
            x: 0.,
            y: 0.,
            width: 360.,
            height: 360.,
        },
        visible: Rect {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.,
        },
        transform: Transform::from_translate(-180., -180.),
    };
    (file, projection, svg)
}

fn render(job: &Request) -> Result<ImageAsset> {
    svg::rasterize(&job.svg, job.key.region, job.transform)
}

#[test]
fn reversing_zoom_reuses_a_late_result_without_waking_the_canvas() {
    let (file, p, svg) = picture();
    let (mut cache, _rx) = Cache::live();
    cache.begin_frame(Viewport::default());
    cache.vector(&p, &svg, 1.).unwrap();
    let (job, _) = cache.demand.borrow().next().unwrap();
    cache.begin_frame(Viewport {
        zoom: 0.5,
        ..Viewport::default()
    });
    cache.vector(&p, &svg, 0.5).unwrap();
    assert!(cache.complete(job.key.clone(), render(&job)).is_none());
    let (small, _) = cache.demand.borrow().next().unwrap();
    assert_eq!(small.key.region.width, 180);
    let (key, image) = cache.complete(small.key.clone(), render(&small)).unwrap();
    cache.insert(key, image);

    cache.begin_frame(Viewport::default());
    let (region, _) = cache.vector(&p, &svg, 1.).unwrap();
    assert_eq!(region.width, 360);
    assert!(cache.demand.borrow().pending.is_empty());
    drop(file);
    cache.prune();
    assert!(cache.tiles.borrow().is_empty());
    assert!(cache.complete(job.key.clone(), render(&job)).is_none());
    assert!(cache.tiles.borrow().is_empty());
}

#[test]
fn pan_reuses_only_complete_same_level_crops_and_reserves_the_actual_pixels() {
    let (_file, mut p, svg) = picture();
    let (cache, _rx) = Cache::live();
    p.visible.width = 0.6;
    cache.vector(&p, &svg, 2.).unwrap();
    let (job, _) = cache.demand.borrow().next().unwrap();
    cache.begin_frame(Viewport::default());
    p.visible.width = 0.3;
    cache.vector(&p, &svg, 2.).unwrap();
    let (key, image) = cache.complete(job.key.clone(), render(&job)).unwrap();
    assert!(cache.demand.borrow().pending.is_empty());
    cache.insert(key, image);

    cache.begin_frame(Viewport::default());
    let (reused, _) = cache.vector(&p, &svg, 2.).unwrap();
    assert!(reused == job.key.region);
    assert_eq!(cache.demand.borrow().pixels, reused.pixels());
    assert!(cache.demand.borrow().pending.is_empty());
    p.visible.x = 0.7;
    cache.vector(&p, &svg, 2.).unwrap();
    assert_eq!(cache.demand.borrow().pending.len(), 1);
    p.visible.x = 0.;
    cache.vector(&p, &svg, 1.).unwrap();
    assert_eq!(cache.demand.borrow().pending.len(), 2);
}

#[test]
fn nested_crops_share_one_reservation_near_the_frame_limit() {
    let (_file, mut p, svg) = picture();
    for first_is_larger in [true, false] {
        let (cache, _rx) = Cache::live();
        for larger in [first_is_larger, !first_is_larger] {
            let side = if larger { 0.70 } else { 0.60 };
            p.visible.width = side;
            p.visible.height = side;
            cache.vector(&p, &svg, 8.).unwrap();
        }
        let demand = cache.demand.borrow();
        assert_eq!(demand.pending.len(), 1);
        assert_eq!(demand.pending[0].key.region.width, 2048);
        assert_eq!(demand.pixels, 2048 * 2048);
    }
}

#[test]
fn a_larger_in_flight_result_replaces_only_the_pixels_it_covers() {
    let (_file, mut p, svg) = picture();
    let (cache, _rx) = Cache::live();
    p.visible.width = 0.70;
    p.visible.height = 0.70;
    cache.vector(&p, &svg, 8.).unwrap();
    let (job, _) = cache.demand.borrow().next().unwrap();
    assert_eq!(job.key.region.pixels(), 2048 * 2048);

    for (other_level, fits) in [(4., true), (4.5, false)] {
        cache.begin_frame(Viewport::default());
        p.visible.width = 0.60;
        p.visible.height = 0.60;
        cache.vector(&p, &svg, 8.).unwrap();
        let mut demand = cache.demand.borrow_mut();
        let other = p.key(Region::whole(p.area, other_level));
        assert!(demand.reserve(&other));
        assert_eq!(demand.complete(&job.key, true), fits);
        assert_eq!(demand.pending.is_empty(), fits);
        assert!(demand.visible.contains(&other));
        let actual = if fits { 2048 } else { 1792 };
        assert_eq!(demand.pixels, other.region.pixels() + actual * actual);
    }
}

#[test]
fn late_jobs_do_not_evict_tiles_when_either_cache_limit_is_full() {
    let (_file, p, svg) = picture();
    let cache = Cache::default();
    let image = ImageAsset::from_premultiplied_rgba8(1, 1, vec![0; 4]).unwrap();
    let late = p.key(Region::whole(p.area, 1.));
    for (count, side) in [(MAX_TILES, 1), (2, 2048)] {
        cache.tiles.borrow_mut().clear();
        for index in 0..count {
            cache.insert(
                Key {
                    angle: index as f32,
                    file: p.file.clone(),
                    region: Region {
                        extent: point(side as f32, side as f32),
                        width: side,
                        height: side,
                        x: 0,
                        y: 0,
                    },
                },
                image.clone(),
            );
        }
        assert!(
            cache
                .complete(
                    late.clone(),
                    svg::rasterize(&svg, late.region, p.transform(late.region))
                )
                .is_none()
        );
        assert_eq!(cache.tiles.borrow().len(), count);
        assert!(cache.find(|k| *k == late).is_none());
    }
}

#[test]
fn a_failed_large_crop_keeps_the_smaller_request_pending() {
    let (_file, mut p, svg) = picture();
    let (cache, _rx) = Cache::live();
    cache.vector(&p, &svg, 2.).unwrap();
    let (job, _) = cache.demand.borrow().next().unwrap();
    cache.begin_frame(Viewport::default());
    p.visible.width = 0.25;
    cache.vector(&p, &svg, 2.).unwrap();
    assert!(
        cache
            .complete(job.key, Err(anyhow::anyhow!("failed")))
            .is_none()
    );
    let (retry, _) = cache.demand.borrow().next().unwrap();
    assert_eq!(retry.key.region.width, 256);
}

fn check_pixels(element: &str, transform: Transform) {
    let xml = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="371">
        <defs>
            <pattern id="p" width="18" height="18" patternUnits="userSpaceOnUse">
                <circle r="4.2" cx="5" cy="6.7" fill="#205173"/>
            </pattern>
            <linearGradient id="g" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stop-color="#f9b88b"/>
                <stop offset="100%" stop-color="#e99968"/>
            </linearGradient>
        </defs>
        {element}
    </svg>"##
    );
    let tree = crate::media::parse_svg(xml.as_bytes()).unwrap();
    let region = Region {
        extent: point(512., 371.),
        width: 251,
        height: 187,
        x: 0,
        y: 0,
    };
    let mut reference = Pixmap::new(region.width, region.height).unwrap();
    resvg::render(&tree, transform, &mut reference.as_mut());
    let actual = svg::rasterize(&tree, region, transform).unwrap();
    for (i, ([r, g, b, a], pixel)) in reference
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.pixels())
        .enumerate()
    {
        assert_eq!([*r.min(a), *g.min(a), *b.min(a), *a], *pixel, "pixel {i}");
    }
}

#[test]
fn cropped_patterns_and_gradients_match_resvg() {
    for element in [
        r#"<rect width="512" height="371" fill="url(#p)"/>"#,
        r#"<rect width="512" height="371" fill="url(#g)"/>"#,
        r##"<rect width="512" height="371" fill="#334455"/>
            <rect y="42" width="512" height="120" fill="url(#g)" fill-opacity="0.4"/>"##,
        r##"<rect width="512" height="371" fill="#334455"/>
            <rect width="512" height="371" fill="url(#p)"/>"##,
        r#"<path d="M0 0H512L460 371 20 371Z" fill="url(#g)"/>"#,
    ] {
        check_pixels(element, Transform::from_row(2., 0., 0., 2., -13., -29.));
        check_pixels(element, Transform::from_row(1.25, 0., 0., 1.25, -8.5, -9.5));
    }
}

#[test]
fn reflected_pattern_preserves_premultiplied_alpha_at_fractional_zoom() {
    check_pixels(
        r#"<g transform="translate(512,371) scale(-1,-1)"><rect width="512" height="371" fill="url(#p)"/></g>"#,
        Transform::from_row(4. / 3., 0., 0., 4. / 3., -66.3, -19.5),
    );
}
