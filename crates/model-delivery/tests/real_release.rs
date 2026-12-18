//! Opt-in: downloads the small tier from the real hosted release into a temporary folder and checks it.
//! Run with DM_REAL_DOWNLOAD=1 (about 2 GB of network). Never runs in CI.
use inference::{Cancel, ModelFolder};
use model_delivery::{parse_asset_manifest, plan_delivery, Downloader};
use world_engine::parse_model_tiers;

const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
const ASSETS: &str = include_str!("../../../data/ai/model-assets.json");

#[test]
fn the_hosted_release_installs_the_small_tier() {
    if std::env::var("DM_REAL_DOWNLOAD").as_deref() != Ok("1") {
        eprintln!("skipped: set DM_REAL_DOWNLOAD=1 to download from the hosted release");
        return;
    }
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(ASSETS, &tiers).unwrap();
    assert!(
        manifest.base_url.starts_with("https://"),
        "baseUrl is not set"
    );
    let tier = tiers.backend("vulkan").unwrap().tiers.first().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path().join("ai"));
    let cache = dir.path().join("ai-checksums.json");

    let plan = plan_delivery(&manifest, tier, "vulkan", &folder, &cache);
    assert!(!plan.is_empty());
    Downloader::new(manifest.base_url.clone(), folder.clone(), cache.clone())
        .fetch(&plan, &mut |_| {}, &Cancel::new())
        .unwrap();
    assert!(plan_delivery(&manifest, tier, "vulkan", &folder, &cache).is_empty());
    assert!(folder.llama_server().is_some());
}
