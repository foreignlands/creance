//! A diagnostic belongs to the local caller. Only the allowlisted projection
//! below can cross an HTTP, event or desktop boundary.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Lock,
    Check,
    Validate,
    Workspace,
    CreateDisk,
    Finalize,
    Record,
    Boot,
    Verify,
    Seal,
    Stop,
    GateCleanup,
    ProxyStart,
    ProxyCleanup,
    Identity,
    Publish,
    Rollback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    InvalidRequest,
    Busy,
    Conflict,
    Recovery,
    Configuration,
    Storage,
    Backend,
    Cleanup,
    Approval,
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct OperationFailure {
    pub stage: Stage,
    pub category: Category,
    pub retryable: bool,
    pub message: String,
    pub next_step: String,
}

#[derive(Debug)]
pub struct Failure {
    stage: Stage,
    category: Category,
    detail: String,
    code: i32,
}

impl Failure {
    pub(crate) fn new(stage: Stage, category: Category, detail: impl Into<String>) -> Self {
        Self {
            stage,
            category,
            detail: detail.into(),
            code: 1,
        }
    }

    pub(crate) fn with_code(mut self, code: i32) -> Self {
        self.code = code;
        self
    }

    pub(crate) fn with_context(mut self, note: impl std::fmt::Display) -> Self {
        self.detail = format!("{} {note}", self.detail);
        self
    }

    pub fn exit_code(&self) -> i32 {
        self.code
    }

    pub fn public(&self) -> OperationFailure {
        use Category::*;
        use Stage::*;
        let (message, next_step) = match (self.stage, self.category) {
            (Record, Recovery) => (
                "操作可能已经生效，但未能确认最终记录。",
                "请先核对环境、磁盘和进程状态，保留原记录，避免重复执行。",
            ),
            (Record, _) => (
                "无法保存操作记录，本次请求尚未执行。",
                "请保留原记录，检查目录权限和磁盘空间。如需停机，核对配置后可用 creance stop。",
            ),
            (_, InvalidRequest) => ("请求参数无效。", "请检查输入内容和参数格式。"),
            (_, Busy) => (
                "环境正在执行另一项操作。",
                "请等待操作完成，再重新检查状态。",
            ),
            (ProxyStart, Recovery) => ("代理变更需要核对。", creance_vm::config::PROXY_RECOVERY),
            (Rollback, _) | (Identity, Recovery) => (
                "身份切换记录需要核对。",
                "保留整个环境和切换记录，核对原资料与候选资料后再恢复。",
            ),
            (_, Internal) => (
                "操作异常中断。",
                "请先检查环境状态和操作记录，再决定是否重试。",
            ),
            (Check, _) => (
                "安全检查未通过或未完成。",
                "请检查运行状态，并查看安全检查报告。",
            ),
            (_, Approval) => ("身份切换未获批准。", "请检查本次操作的授权。"),
            (_, Configuration) => ("环境配置无法使用。", "请核对环境目录和配置，再重新检查。"),
            (_, Recovery) => (
                "无法确认环境记录与磁盘一致。",
                "请保留磁盘和工作区，核对环境状态和备份后再操作。",
            ),
            (_, Conflict) => (
                "当前状态与请求不一致。",
                "请重新检查环境，确认当前操作和配置。",
            ),
            (Lock, _) => ("无法锁定环境。", "请检查环境目录权限和锁文件。"),
            (Workspace, _) => ("无法准备工作区。", "请检查工作区路径、目录权限和磁盘空间。"),
            (CreateDisk, _) => (
                "虚拟机创建失败。",
                "请检查虚拟机工具和磁盘空间，重新检查是否已留下磁盘。",
            ),
            (Boot, _) => (
                "虚拟机启动未完成。",
                "请检查虚拟机运行状态和可用资源后再试。",
            ),
            (Verify, _) => (
                "启动后的出口验证未通过。",
                "请先停止环境，检查网络隔离和出口配置。",
            ),
            (Seal, _) => (
                "虚拟机未完成隔离重启。",
                "请检查临时实例是否已停止，再核对网络隔离状态。",
            ),
            (Stop, _) => (
                "无法确认虚拟机已停止。",
                "请重新检查运行状态，确认停止前不要切换身份。",
            ),
            (GateCleanup, _) => ("闸门清理未完成。", "请检查闸门与隧道状态，再尝试停止环境。"),
            (ProxyStart, _) => (
                "代理核心启动失败。",
                "请核对节点选择、环境配置和代理运行状态。",
            ),
            (ProxyCleanup, _) => ("代理清理未完成。", "请检查代理进程状态，再尝试停止环境。"),
            (Finalize, _) => (
                "未能写入环境状态。",
                "请保留已有磁盘，检查可用空间和目录权限。",
            ),
            (Identity | Publish, _) => (
                "身份切换未完成。",
                "请核对当前身份、备份及切换记录后再操作。",
            ),
            (Validate, _) => ("环境检查未完成。", "请重新检查配置、实例和运行状态。"),
        };
        OperationFailure {
            stage: self.stage,
            category: self.category,
            retryable: self.category == Busy || self.category == Cleanup,
            message: message.into(),
            next_step: next_step.into(),
        }
    }

    pub fn summary(&self) -> String {
        let public = self.public();
        format!("{}{}", public.message, public.next_step)
    }
}

// For CLI diagnostics only. Never serialize Failure or forward Display to clients.
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_diagnostics_are_not_wire_fields() {
        let f = Failure::new(
            Stage::Verify,
            Category::Backend,
            "token=private /home/private",
        )
        .with_code(17);
        assert_eq!(f.exit_code(), 17);
        assert!(f.to_string().contains("private"));
        assert!(!f.summary().contains("private"));
        assert!(
            !serde_json::to_string(&f.public())
                .unwrap()
                .contains("private")
        );
    }
}
