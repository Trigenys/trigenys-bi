//! Explicit execution routing. A route is not permission to execute arbitrary SQL.
use crate::connectors::ConnectorKind;

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum SqlSource {
    LocalModel,
    Connected(ConnectorKind),
    SqlServer,
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum SqlIntent {
    ModelVisual,
    TrustedDesktopPreview,
    UntrustedOrImportedSql,
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum SqlRoute {
    ExistingSemanticEngine,
    ExistingLocalPreview,
    ExistingConnectorPreview,
    NativeSqlServerRequired,
    Denied,
}

/// Role simulation is a restriction on raw preview routes, not an authenticated
/// identity. Only the existing semantic engine is eligible under active roles.
pub(crate) fn decide(source:SqlSource,intent:SqlIntent,active_roles:bool)->SqlRoute {
    match (source,intent,active_roles) {
        (SqlSource::LocalModel,SqlIntent::ModelVisual,_)=>SqlRoute::ExistingSemanticEngine,
        (_,_,true)=>SqlRoute::Denied,
        (_,SqlIntent::UntrustedOrImportedSql,_)=>SqlRoute::Denied,
        (SqlSource::LocalModel,SqlIntent::TrustedDesktopPreview,false)=>SqlRoute::ExistingLocalPreview,
        (SqlSource::Connected(_),SqlIntent::TrustedDesktopPreview,false)=>SqlRoute::ExistingConnectorPreview,
        (SqlSource::SqlServer,SqlIntent::TrustedDesktopPreview,false)=>SqlRoute::NativeSqlServerRequired,
        _=>SqlRoute::Denied,
    }
}

pub(crate) fn require_raw_preview(active_roles:bool)->Result<(),String>{
    match decide(SqlSource::LocalModel,SqlIntent::TrustedDesktopPreview,active_roles) {
        SqlRoute::ExistingLocalPreview=>Ok(()),
        _=>Err("Raw SQL and table previews are unavailable while viewing as a role. Use the semantic report view.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roles_only_allow_semantic_model_route(){
        for source in [SqlSource::LocalModel,SqlSource::Connected(ConnectorKind::Postgres),SqlSource::SqlServer] {
            for intent in [SqlIntent::TrustedDesktopPreview,SqlIntent::UntrustedOrImportedSql] {
                assert_eq!(decide(source,intent,true),SqlRoute::Denied);
            }
        }
        assert_eq!(decide(SqlSource::LocalModel,SqlIntent::ModelVisual,true),SqlRoute::ExistingSemanticEngine);
        assert!(require_raw_preview(true).is_err());
        assert!(require_raw_preview(false).is_ok());
    }
    #[test]
    fn existing_connectors_are_explicit_and_never_automatic_fallback(){
        for kind in [ConnectorKind::Sqlite,ConnectorKind::DuckdbFile,ConnectorKind::Postgres,ConnectorKind::Mysql,ConnectorKind::ParquetGlob] {
            assert_eq!(decide(SqlSource::Connected(kind),SqlIntent::TrustedDesktopPreview,false),SqlRoute::ExistingConnectorPreview);
            assert_eq!(decide(SqlSource::Connected(kind),SqlIntent::UntrustedOrImportedSql,false),SqlRoute::Denied);
            assert_eq!(decide(SqlSource::Connected(kind),SqlIntent::ModelVisual,false),SqlRoute::Denied);
        }
        assert_eq!(decide(SqlSource::SqlServer,SqlIntent::TrustedDesktopPreview,false),SqlRoute::NativeSqlServerRequired);
        assert_eq!(decide(SqlSource::SqlServer,SqlIntent::UntrustedOrImportedSql,false),SqlRoute::Denied);
        assert_eq!(decide(SqlSource::LocalModel,SqlIntent::UntrustedOrImportedSql,false),SqlRoute::Denied);
    }
}
