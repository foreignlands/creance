use creance::api::{CoreState, StoreState};

pub(crate) fn tray_tip(core: CoreState, store: StoreState, nodes: usize, instance: &str) -> String {
    let core = match core {
        CoreState::Running => "运行中",
        CoreState::Unknown => "状态未知",
    };
    let count = match store {
        StoreState::Empty | StoreState::Loaded => nodes.to_string(),
        StoreState::Unknown => "未知".to_owned(),
    };
    format!("creance — 核心{core} · 节点 {count} · {instance}")
}
