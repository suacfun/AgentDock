use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::error::{AgentDockError, Result};
use crate::plan::OperationPlan;

/// Server-side pending plans. Payloads never need to be sent back from the
/// frontend; the UI only receives the serialized preview fields.
#[derive(Clone, Default)]
pub struct PlanStore {
    plans: Arc<Mutex<HashMap<String, OperationPlan>>>,
}

impl PlanStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, plan: OperationPlan) -> String {
        let id = plan.id.clone();
        if let Ok(mut guard) = self.plans.lock() {
            guard.insert(id.clone(), plan);
        }
        id
    }

    pub fn get(&self, id: &str) -> Result<OperationPlan> {
        let guard = self
            .plans
            .lock()
            .map_err(|_| AgentDockError::Internal("plan store lock was poisoned".into()))?;
        guard
            .get(id)
            .cloned()
            .ok_or_else(|| AgentDockError::PlanNotFound(id.to_string()))
    }

    /// Remove and return a plan so the same plan cannot be executed twice.
    pub fn take(&self, id: &str) -> Result<OperationPlan> {
        let mut guard = self
            .plans
            .lock()
            .map_err(|_| AgentDockError::Internal("plan store lock was poisoned".into()))?;
        guard
            .remove(id)
            .ok_or_else(|| AgentDockError::PlanNotFound(id.to_string()))
    }

    pub fn remove(&self, id: &str) -> Option<OperationPlan> {
        self.plans.lock().ok().and_then(|mut guard| guard.remove(id))
    }

    pub fn prune_expired(&self) {
        if let Ok(mut guard) = self.plans.lock() {
            guard.retain(|_, plan| !plan.is_expired());
        }
    }

    pub fn len(&self) -> usize {
        self.plans.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::PlanKind;

    #[test]
    fn plan_can_only_be_taken_once() {
        let store = PlanStore::new();
        let plan = OperationPlan::new(PlanKind::Generic, "test", vec![], vec![]);
        let id = store.insert(plan);
        assert_eq!(store.len(), 1);
        assert!(store.take(&id).is_ok());
        assert!(matches!(store.take(&id), Err(AgentDockError::PlanNotFound(_))));
    }
}
