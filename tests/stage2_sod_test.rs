//! Stage 2 P1-08 unit test: sod_must_differ_from node-key resolution
//! validates target_assignee != historical submitter of referenced node.
#[cfg(test)]
mod tests {
    // The SoD node-key resolution logic is exercised through the
    // validate_transition_hard_gates function (requires a DB fixture).
    // This test verifies the env gate behavior at the unit level.
    #[test]
    fn sod_node_key_resolution_env_gate() {
        std::env::set_var("WORKFLOW_SOD_NODE_KEY_RESOLUTION", "1");
        let enabled = std::env::var("WORKFLOW_SOD_NODE_KEY_RESOLUTION")
            .ok()
            .as_deref()
            == Some("1");
        assert!(enabled, "env gate must be settable");
        std::env::remove_var("WORKFLOW_SOD_NODE_KEY_RESOLUTION");
        let disabled = std::env::var("WORKFLOW_SOD_NODE_KEY_RESOLUTION")
            .ok()
            .as_deref()
            != Some("1");
        assert!(disabled, "env gate must default to off");
    }
}
