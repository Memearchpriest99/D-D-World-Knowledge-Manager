//! The fake backend's embeddings stand in for a real embedding model: texts that share words are close,
//! texts that share none are not, and the instruction before a query is not part of what it means. This is
//! what lets engine tests and the e2e build check retrieval ranking and weak retrieval without a GPU.
mod support;

use inference::Priority;
use support::{rtx, Rig};

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[test]
fn fake_vectors_are_close_for_shared_words_and_far_for_none() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let embed = |text: &str| ai.embed(text, Priority::Foreground).unwrap();

    let query = embed("Instruct: Given a question about a fantasy world, retrieve the lore.\nQuery: Who rules Harasia?");
    let harasia = embed("Harasia\nType: City\nHook: A walled city on the river.");
    let flagon = embed("The Gilded Flagon\nType: Dungeon/POI\nHook: A tavern by the docks.");

    let related = cosine(&query, &harasia);
    let unrelated = cosine(&query, &flagon);
    assert!(related > 0.15, "a shared word makes texts close: {related}");
    assert!(
        unrelated.abs() < 0.1,
        "no shared word, no closeness: {unrelated}"
    );
    assert_eq!(
        embed("Harasia"),
        embed("Harasia"),
        "the same text embeds the same way"
    );
    let norm: f32 = harasia.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-4, "unit length: {norm}");
}
