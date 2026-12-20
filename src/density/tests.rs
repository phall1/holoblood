use super::*;

#[test]
fn diff_reports_moved_points_even_with_identical_totals() -> Result<()> {
    let world = |input: &[u8]| -> Result<World> {
        Ok(World {
            density: Some(Density::ingest(
                input,
                false,
                "fixture".into(),
                "observed".into(),
            )?),
            ..World::default()
        })
    };
    let a = world(b"10,20\n")?;
    let b = world(b"11,20\n")?;
    let diff = crate::analysis::diff;
    assert_eq!(diff(&a, &b)["settings"]["density"]["changed_cells"], 2);
    assert_eq!(
        diff(&a, &World::default())["settings"]["density"]["changed_cells"],
        1
    );
    assert!(diff(&a, &a)["settings"].get("density").is_none());
    Ok(())
}

#[test]
#[ignore = "regenerates one billion synthetic records; run in release mode"]
fn briefing_grid_matches_billion_point_session() -> Result<()> {
    let fresh = Density::synthetic(1_000_000_000, 42)?;
    let compressed = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/site/atlas.bin"))?;
    let published = Grid::decode(&STANDARD.encode(compressed))?;
    assert_eq!(published.occupied, 705657);
    assert_eq!(published.cell(36.82, -1.29).count, 1079385);
    assert!(fresh.grid.levels == published.levels);
    for level in published.levels {
        assert_eq!(level.iter().sum::<u32>(), 1_000_000_000);
    }
    Ok(())
}

#[test]
fn all_levels_conserve_counts_including_edges() -> Result<()> {
    let d = Density::ingest(
        &b"-180,90\n180,-90\n0,0\n0,0\n"[..],
        false,
        "test".into(),
        "simulated".into(),
    )?;
    let g = &d.grid;
    assert_eq!((g.total, g.occupied, g.levels.len()), (4, 3, 11));
    for (level, cells) in g.levels.iter().enumerate() {
        assert_eq!(cells.len(), CELLS >> (2 * level));
        assert_eq!(cells.iter().sum::<u32>(), 4);
    }
    assert_eq!(g.levels[0][0], 1);
    assert_eq!(g.levels[0][CELLS - 1], 1);
    assert_eq!(g.cell(0., 0.).count, 2);
    assert!(d.locate(0).is_err());
    let restored: Density = serde_json::from_slice(&serde_json::to_vec(&d)?)?;
    assert_eq!(d, restored);
    Ok(())
}

#[test]
fn reject_invalid_sources_and_truncated_records() {
    for bytes in ["", "2,91", "-181,0", "NaN,0", "1,2,3"] {
        assert!(
            Density::ingest(bytes.as_bytes(), false, "sensor".into(), "observed".into()).is_err()
        );
    }
    assert!(Density::ingest(&[0u8; 7][..], true, "test".into(), "observed".into()).is_err());
    assert!(Grid::decode("bad!").is_err());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn gpu_density_and_camera_picking_agree() -> Result<()> {
    let mut w = World::default();
    w.camera.pitch = 0.;
    let pairs = [0.0_f32, 0., 90., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    w.density = Some(Density::ingest(
        &pairs[..],
        true,
        "sensor".into(),
        "observed".into(),
    )?);
    let s = crate::scene::build(&w, 401, 401);
    let layer = s.density.as_ref().unwrap();
    assert_eq!(layer.pick(200.5, 200.5).unwrap().count, 1);
    assert!(layer.pick(0., 0.).is_none());
    let pixels = crate::gpu::render(&s, 401, 401)?;
    let center = 4 * (200 * 401 + 200);
    assert!(
        pixels[center] > 80,
        "expected hot center {:?}",
        &pixels[center..center + 4]
    );
    Ok(())
}
