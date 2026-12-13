pub(crate) mod repair;
pub(crate) mod window;

pub(crate) use window::{ChestWindowTemplate, ForgingSessions};

use pumpkin_plugin_api::ItemStack;

use repair::RepairPlan;

/// Forging operation determined from the two input slots.
///
/// New forging modes can be added as additional variants here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ForgingOperation {
    ItemRepair(RepairPlan),
}

/// Classifies the current forging input stacks into an executable operation for a forging level, if any.
pub(crate) async fn classify_operation(
    first: &ItemStack,
    second: &ItemStack,
    level: u32,
) -> Option<ForgingOperation> {
    if let Some(plan) = repair::plan_repair(first, second, level).await {
        return Some(ForgingOperation::ItemRepair(plan));
    }
    None
}
