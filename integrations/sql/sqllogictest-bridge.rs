//! Reuse SQLLogicTest's real parser, runner, sorting and oracle comparator.
use sqllogictest::{DB,DBOutput,DefaultColumnType,Runner,ColumnType,strict_column_validator};
use std::{io::{self,BufRead,BufReader,Write},process::{Child,ChildStdin,ChildStdout,Command,Stdio},sync::{Arc,atomic::{AtomicUsize,Ordering}},path::PathBuf};
fn decode(s:&str)->io::Result<String>{
    if s.len()%2!=0{return Err(io::Error::other("odd hex"))}
    let bytes=(0..s.len()).step_by(2).map(|i|u8::from_str_radix(&s[i..i+2],16).map_err(io::Error::other)).collect::<Result<Vec<_>,_>>()?;
    String::from_utf8(bytes).map_err(io::Error::other)
}
fn json_string(s:&str)->String {
    let mut r=String::from("\"");
    for c in s.chars(){match c {
        '"'=>r.push_str("\\\""),'\\'=>r.push_str("\\\\"),'\n'=>r.push_str("\\n"),'\r'=>r.push_str("\\r"),'\t'=>r.push_str("\\t"),
        c if (c as u32)<32=>r.push_str(&format!("\\u{:04x}",c as u32)),
        c=>r.push(c),
    }}
    r.push('"');r
}
struct Bridge{child:Child,input:ChildStdin,output:BufReader<ChildStdout>,count:Arc<AtomicUsize>}
impl Bridge {
    fn new(binary:&PathBuf,count:Arc<AtomicUsize>)->io::Result<Self>{
        let mut child=Command::new(binary).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()?;
        let input=child.stdin.take().unwrap();let output=BufReader::new(child.stdout.take().unwrap());
        Ok(Self{child,input,output,count})
    }
    fn line(&mut self)->io::Result<String>{
        let mut s=String::new();if self.output.read_line(&mut s)?==0{return Err(io::Error::other("bridge closed"))}
        Ok(s.trim_end_matches(['\r','\n']).to_string())
    }
}
impl Drop for Bridge{fn drop(&mut self){let _=self.child.kill();let _=self.child.wait();}}
impl DB for Bridge {
    type Error=io::Error;type ColumnType=DefaultColumnType;
    fn engine_name(&self)->&str{"duckdb"}
    fn run(&mut self,sql:&str)->io::Result<DBOutput<Self::ColumnType>>{
        self.count.fetch_add(1,Ordering::Relaxed);
        writeln!(self.input,"{}",json_string(sql))?;self.input.flush()?;
        let header=self.line()?;let parts:Vec<_>=header.split('\t').collect();
        match parts.as_slice(){
            ["S",n]=>Ok(DBOutput::StatementComplete(n.parse().map_err(io::Error::other)?)),
            ["E",s]=>Err(io::Error::other(decode(s)?)),
            ["R",cols,rows,families]=>{
                let cols:usize=cols.parse().map_err(io::Error::other)?;
                let rows:usize=rows.parse().map_err(io::Error::other)?;
                if cols>256||rows>100000{return Err(io::Error::other("fixture result budget exceeded"))}
                let types:Vec<_>=families.chars().map(|c| DefaultColumnType::from_char(c).unwrap()).collect();
                if types.len()!=cols{return Err(io::Error::other("type count mismatch"))}
                let mut data=Vec::new();
                for _ in 0..rows{let s=self.line()?;let row=s.split('\t').map(decode).collect::<io::Result<Vec<_>>>()?;
                    if row.len()!=cols{return Err(io::Error::other("column count mismatch"))}data.push(row);}
                Ok(DBOutput::Rows{types,rows:data})
            },
            _=>Err(io::Error::other(format!("Invalid bridge header {header}"))),
        }
    }
}
#[test]
fn trigenys_upstream_duckdb_result_corpus(){
    let bin=PathBuf::from(std::env::var_os("TRIGENYS_SQL_BRIDGE").unwrap());
    let root=PathBuf::from(std::env::var_os("TRIGENYS_DUCKDB_FIXTURES").unwrap());
    let files=[
        ("test/sql/setops/test_except.test",12usize),
        ("test/sql/setops/test_union_order.test",2),
        ("test/sql/setops/test_union_subquery.test",3),
        ("test/sql/window/test_window_rows.test",38),
        ("test/sql/pivot/pivot_empty.test",6),
    ];
    let mut failures=Vec::new();let mut total=0;
    for (name,expected) in files {
        let count=Arc::new(AtomicUsize::new(0));let b=bin.clone();let c=count.clone();
        let mut runner=Runner::new(move || {let b=b.clone();let c=c.clone();async move {Bridge::new(&b,c)}});
        let result=runner.run_file(root.join(name));
        let executed=count.load(Ordering::Relaxed);total+=executed;
        println!("UPSTREAM SQL {name}: executed={executed}/{expected}; result={result:?}");
        if executed!=expected||result.is_err(){failures.push(name);}
    }
    assert!(failures.is_empty(),"Upstream corpus failures: {failures:?}; executed={total}/61");
    assert_eq!(total,61);
}

#[test]
fn trigenys_upstream_strict_column_families(){
    let bin=PathBuf::from(std::env::var_os("TRIGENYS_SQL_BRIDGE").unwrap());
    let root=PathBuf::from(std::env::var_os("TRIGENYS_DUCKDB_FIXTURES").unwrap());
    // DuckDB sometimes uses I as a generic result placeholder (even for
    // VARCHAR). Only files whose annotations truly describe these families
    // are eligible for this strict gate. Keep the original value gate intact.
    let files=[
        ("test/sql/setops/test_union_order.test",2usize),
        ("test/sql/setops/test_union_subquery.test",3),
        ("test/sql/cte/test_bug_922.test",1),
    ];
    let mut total=0;
    let mut failures=Vec::new();
    for (name,expected) in files {
        let count=Arc::new(AtomicUsize::new(0));let b=bin.clone();let c=count.clone();
        let mut runner=Runner::new(move || {let b=b.clone();let c=c.clone();async move {Bridge::new(&b,c)}});
        runner.with_column_validator(strict_column_validator);
        let result=runner.run_file(root.join(name));
        let executed=count.load(Ordering::Relaxed);total+=executed;
        println!("UPSTREAM STRICT TYPES {name}: executed={executed}/{expected}; result={result:?}");
        if executed!=expected||result.is_err(){failures.push(name);}
    }
    assert!(failures.is_empty(),"Strict type corpus failures: {failures:?}; executed={total}/6");
    assert_eq!(total,6);
}
