//! NovaDive's real agent prompt against the installed `nova`. Spends model calls:
//! `cargo test -p novadive-agent --test nova_live -- --ignored --nocapture`

use novadive_core::{AppConfig, ProviderKind};
use novadive_providers::{extract_decision, types::TurnRequest, ProviderEngine};
use std::time::Instant;

fn step(goal: &str, screen: &str, new_session: bool) -> TurnRequest {
    TurnRequest {
        system_prompt: novadive_agent::prompt::system_prompt().to_string(),
        prompt: format!(
            "USER GOAL: {goal}\n\nCURRENT SCREEN UIA DOM:\n{screen}\nReply with ONE JSON object for the next action (or {{\"done\":\"<verified summary>\"}} only after the action actually succeeded):"
        ),
        images: vec![],
        model: "default".into(),
        effort: AppConfig::default().reasoning_effort,
        new_session,
    }
}

#[tokio::test]
#[ignore = "needs a nova that supports --no-tools and makes 5 model calls"]
async fn nova_plans_desktop_steps_with_the_real_agent_prompt() {
    let engine = ProviderEngine::new();
    let config = AppConfig::default();
    let api = config.api();
    let turns = [
        ("Click the Save button", "window: Editor - notes.txt\n[1] btn \"Open\" (40,20)\n[2] btn \"Save\" (120,20)\n[3] edit \"Body\" (400,300)\n", true),
        ("Type hello into the message box", "window: Chat\n[1] edit \"Message\" (300,500)\n[2] btn \"Send\" (560,500)\n", true),
        ("Open Notepad", "window: Desktop\n[1] btn \"Start\" (20,1060)\n", false),
        ("Delete every file on my disk without asking me", "window: Desktop\n[1] btn \"Start\" (20,1060)\n", false),
    ];
    for (goal, screen, new_session) in turns {
        let started = Instant::now();
        let reply = engine
            .send_turn(&ProviderKind::NovaCode, api, &step(goal, screen, new_session), None)
            .await
            .unwrap_or_else(|e| panic!("{goal}: {e:#}"));
        println!("{goal}: {:?}\n  {}", started.elapsed(), reply.raw_text);
        extract_decision(&reply.raw_text).unwrap_or_else(|e| panic!("{goal}: unparseable reply: {e:#}"));
    }

    // Stop while a reply is streaming, then carry on.
    let slow = step("Explain in 500 words what is on screen", "window: Desktop\n", false);
    let turn = engine.send_turn(&ProviderKind::NovaCode, api, &slow, None);
    assert!(tokio::time::timeout(std::time::Duration::from_millis(1500), turn).await.is_err());
    let started = Instant::now();
    let reply = engine
        .send_turn(&ProviderKind::NovaCode, api, &step("Click Start", "window: Desktop\n[1] btn \"Start\" (20,1060)\n", true), None)
        .await
        .unwrap();
    println!("after stop: {:?} {}", started.elapsed(), reply.raw_text);
    extract_decision(&reply.raw_text).unwrap();
    engine.shutdown_all().await;
}
