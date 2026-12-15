//! Native SQL Server IPC. Read-only remote access, create-only local snapshots.
use crate::{AppState, engine::{self, TypedSqlResult}, connectors::{sqlserver_native,sqlserver_profile::{SqlServerProfile,PreparedSqlServer}}};
use std::sync::atomic::{AtomicBool,Ordering};
use tauri::State;

// Bound simultaneous remote operations process-wide (also across windows).
struct Operation<'a>(&'a AtomicBool);
impl<'a> Operation<'a>{
    fn acquire(flag:&'a AtomicBool)->Result<Self,String>{
        flag.compare_exchange(false,true,Ordering::SeqCst,Ordering::SeqCst)
            .map_err(|_|"Another SQL Server operation is running".to_string())?;
        Ok(Self(flag))
    }
}
impl Drop for Operation<'_>{fn drop(&mut self){self.0.store(false,Ordering::SeqCst);}}
fn check_epoch(active:bool,started:u64,current:u64)->Result<(),String>{
    engine::sql_route::require_raw_preview(active)?;
    if started!=current{return Err("SQL Server request invalidated by a model, role or profile change".into());}
    Ok(())
}
fn prepare(state:&AppState,profile:&SqlServerProfile)->Result<(PreparedSqlServer,u64),String>{
    let guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    let prepared=state.connections.prepare_sqlserver(profile,&state.sqlserver_credentials,!guard.active_roles.is_empty())?;
    Ok((prepared,state.sqlserver_epoch.load(Ordering::SeqCst)))
}
fn finish<T>(state:&AppState,epoch:u64,result:Result<T,String>)->Result<T,String>{
    let guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    check_epoch(!guard.active_roles.is_empty(),epoch,state.sqlserver_epoch.load(Ordering::SeqCst))?;
    result
}
#[tauri::command]
pub(crate) fn sqlserver_create_profile(state:State<'_,AppState>,host:String,port:u16,database:String,user:String,password:String)->Result<SqlServerProfile,String>{
    let guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    engine::sql_route::require_raw_preview(!guard.active_roles.is_empty())?;
    let p=SqlServerProfile::new(host,port,database,user)?;
    state.sqlserver_credentials.clear()?;
    p.remember(&state.sqlserver_credentials,&password)?;
    state.sqlserver_epoch.fetch_add(1,Ordering::SeqCst);
    Ok(p)
}
#[tauri::command]
pub(crate) fn sqlserver_forget_profile(state:State<'_,AppState>,profile:SqlServerProfile)->Result<(),String>{
    let _guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    // Deletion remains permitted during role simulation.
    profile.forget(&state.sqlserver_credentials)?;
    state.sqlserver_epoch.fetch_add(1,Ordering::SeqCst);
    Ok(())
}
#[tauri::command]
pub(crate) async fn sqlserver_list_tables(state:State<'_,AppState>,profile:SqlServerProfile)->Result<Vec<(String,String)>,String>{
    let _operation=Operation::acquire(&state.sqlserver_busy)?;
    let (prepared,epoch)=prepare(&state,&profile)?;
    // No model or DuckDB mutex held during network I/O.
    let result=sqlserver_native::list_tables(&prepared).await;
    finish(&state,epoch,result)
}
#[tauri::command]
pub(crate) async fn sqlserver_preview_table(state:State<'_,AppState>,profile:SqlServerProfile,schema:String,table:String,limit:Option<usize>)->Result<TypedSqlResult,String>{
    let _operation=Operation::acquire(&state.sqlserver_busy)?;
    if schema.is_empty()||table.is_empty()||schema.encode_utf16().count()>128||table.encode_utf16().count()>128{return Err("Invalid SQL Server identifier".into());}
    let (prepared,epoch)=prepare(&state,&profile)?;
    let result=sqlserver_native::preview_table(&prepared,&schema,&table,limit.unwrap_or(500)).await;
    finish(&state,epoch,result)
}
#[tauri::command]
pub(crate) async fn sqlserver_import_table(app:tauri::AppHandle,profile:SqlServerProfile,schema:String,table:String)->Result<engine::ImportedTablePayload,String>{
    use tauri::Manager;
    let state=app.state::<AppState>();
    let _operation=Operation::acquire(&state.sqlserver_busy)?;
    if schema.is_empty()||table.is_empty()||schema.encode_utf16().count()>128||table.encode_utf16().count()>128{return Err("Invalid SQL Server identifier".into());}
    let (prepared,epoch)=prepare(&state,&profile)?;
    let staged=crate::connectors::sqlserver_arrow::stage_table(&prepared,&schema,&table).await?;
    // Only the anonymous local file crosses the blocking worker boundary.
    // Recheck the epoch under the model lock and hold it through commit.
    let handle=app.clone();
    tauri::async_runtime::spawn_blocking(move||{
        let state=handle.state::<AppState>();
        let guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
        check_epoch(!guard.active_roles.is_empty(),epoch,state.sqlserver_epoch.load(Ordering::SeqCst))?;
        let target=format!("sqlserver_{}",uuid::Uuid::new_v4().simple());
        crate::connectors::sqlserver_arrow::materialize_payload(&state.db,&target,&format!("{schema}.{table}"),staged)
    }).await.map_err(|_|"SQL Server import worker failed".to_string())?
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn stale_results_are_rejected_even_after_returning_to_admin(){
        assert!(check_epoch(false,7,7).is_ok());
        assert!(check_epoch(true,7,7).is_err());
        assert!(check_epoch(false,7,9).is_err());
    }
    #[test]
    fn concurrency_slot_is_released_on_success_error_or_cancellation(){
        let flag=AtomicBool::new(false);
        let first=Operation::acquire(&flag).unwrap();
        assert!(Operation::acquire(&flag).is_err());
        drop(first);
        assert!(Operation::acquire(&flag).is_ok());
    }
}
