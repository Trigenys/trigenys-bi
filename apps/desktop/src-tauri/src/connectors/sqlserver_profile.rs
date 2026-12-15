//! Native SQL Server connection profile. Password stays in its dedicated OS keyring.
//! The existing OS credential store owns the password; profile JSON never does.
use super::CredentialStore;
use serde::{Deserialize,Serialize};

#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct SqlServerProfile {
    pub id:String,
    pub host:String,
    pub port:u16,
    pub database:String,
    pub user:String,
}

// Intentionally neither Debug nor Serialize: contains secret.
pub struct PreparedSqlServer {
    pub profile:SqlServerProfile,
    password:String,
}
impl PreparedSqlServer {
    pub fn password(&self)->&str{&self.password}
}
impl SqlServerProfile {
    pub fn new(host:String,port:u16,database:String,user:String)->Result<Self,String>{
        let p=Self{id:uuid::Uuid::new_v4().to_string(),host,port,database,user};
        p.validate()?;Ok(p)
    }
    fn validate(&self)->Result<(),String>{
        uuid::Uuid::parse_str(&self.id).map_err(|_|"Invalid SQL Server profile ID")?;
        if self.port==0||[&self.host,&self.database,&self.user].iter().any(|v|v.trim().is_empty()||v.len()>512||v.chars().any(char::is_control)){
            return Err("Invalid SQL Server connection profile".into());
        }
        Ok(())
    }
    fn key(&self)->Result<String,String>{
        use sha2::{Digest,Sha256};
        self.validate()?;
        // Bind saved secret to exact endpoint/database/user; an edited profile
        // cannot retrieve an old endpoint's password.
        let bytes=serde_json::to_vec(&(&self.id,&self.host,self.port,&self.database,&self.user)).map_err(|_|"Invalid profile")?;
        Ok(format!("sqlserver:{}",Sha256::digest(bytes).iter().map(|b|format!("{b:02x}")).collect::<String>()))
    }
    pub fn remember(&self,store:&dyn CredentialStore,password:&str)->Result<(),String>{
        if password.is_empty() || password.len()>4096 {return Err("Invalid SQL Server password length".into());}
        store.set(&self.key()?,password).map_err(|_|"Could not save SQL Server credential".into())
    }
    pub fn prepare(&self,store:&dyn CredentialStore)->Result<PreparedSqlServer,String>{
        let password=store.get(&self.key()?).map_err(|_|"Could not retrieve SQL Server credential")?
            .filter(|s|!s.is_empty()).ok_or("SQL Server credential missing")?;
        Ok(PreparedSqlServer{profile:self.clone(),password})
    }
    pub fn forget(&self,store:&dyn CredentialStore)->Result<(),String>{
        store.delete(&self.key()?).map_err(|_|"Could not delete SQL Server credential".into())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::connectors::InMemoryCredentialStore;
    #[test]
    fn profiles_bind_credentials_and_never_serialize_secrets(){
        let store=InMemoryCredentialStore::new();
        let p=SqlServerProfile::new("db.example.test".into(),1433,"sales".into(),"reader".into()).unwrap();
        assert!(p.prepare(&store).is_err());
        p.remember(&store,"test-only").unwrap();
        assert_eq!(p.prepare(&store).unwrap().password(),"test-only");
        let serialized=serde_json::to_string(&p).unwrap();
        assert!(!serialized.contains("test-only"));
        let mut changed=p.clone();changed.host="other.example.test".into();
        assert!(changed.prepare(&store).is_err());
        p.forget(&store).unwrap();assert!(p.prepare(&store).is_err());
        assert!(SqlServerProfile::new("".into(),1433,"sales".into(),"reader".into()).is_err());
    }
}
