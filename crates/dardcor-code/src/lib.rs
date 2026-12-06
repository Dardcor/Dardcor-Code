/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub use dardcor_agent_engine as agent_engine;
pub use dardcor_buffer as buffer;
pub use dardcor_core as core;
pub use dardcor_desktop as desktop;
pub use dardcor_mitm as mitm;
pub use dardcor_pty as pty;
pub use dardcor_router as router;
pub use dardcor_storage as storage;
pub use dardcor_tools as tools;

pub struct DardcorCodeUnified;

impl DardcorCodeUnified {
    pub fn version() -> &'static str {
        "1.0.1"
    }

    pub async fn run_router(port: u16) -> Result<(), Box<dyn std::error::Error>> {
        let app = router::create_router();
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let listener = tokio::net::TcpListener::bind(addr).await?;
        axum::serve(listener, app).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unified_version() {
        assert_eq!(DardcorCodeUnified::version(), "1.0.1");
    }

    #[test]
    fn test_subsystem_linkage() {
        assert_eq!(agent_engine::version(), "1.0.1");
        assert_eq!(buffer::version(), "1.0.1");
        assert_eq!(core::version(), "1.0.1");
        assert_eq!(desktop::version(), "1.0.1");
        assert_eq!(mitm::version(), "1.0.1");
        assert_eq!(pty::version(), "1.0.1");
        assert_eq!(router::version(), "1.0.1");
        assert_eq!(storage::version(), "1.0.1");
        assert_eq!(tools::version(), "1.0.1");
    }
}
