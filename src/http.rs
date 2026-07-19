use crate::Server;
use reqwest::Response;
use std::borrow::Borrow;
use std::collections::HashSet;
use std::fmt::Display;
use tokio::task::JoinSet;

impl Server {
	async fn get(&self,path:impl Display) -> reqwest::Result<Response> {
		let url = if self.is_rudicom{
			format!("{}/api{path}",self.url)
		} else { format!("{}{path}",self.url) };
		reqwest::get(url).await
	}
	async fn get_opt(&self,path:impl Display) -> reqwest::Result<Option<Response>> {
		let response = self.get(path).await?;
		if response.status().is_success() {Ok(Some(response))}
		else if response.status() == 404{Ok(None)}
		else { Err(response.error_for_status().unwrap_err()) }
	}
	async fn get_json(&self,path:impl Display) -> reqwest::Result<Option<serde_json::Value>> {
		match self.get_opt(path).await?
		{
			Some(r) => r.json().await,
			None => Ok(None)
		}
	}
	async fn lookup(&self,uid:impl Display,table:impl Display) -> reqwest::Result<Option<(serde_json::Value,serde_json::Value)>> {
		let url = format!("/{table}/{uid}");
		if self.is_rudicom {
			match self.get_json(url).await{
				Ok(Some(v)) => {
					let top = self.get_json(format!("/{table}/{uid}/parents")).await?
						.and_then(|v| v.as_array().and_then(|v|v.last().cloned()))
						.expect("no parents");

					Ok(Some((v,top)))
				},
				Ok(None) => Ok(None),
				Err(e) => Err(e),
			}
		} else { todo!() }

	}

	/// check if images exist on db
	/// returns (images_found,images_missing,images_on_db_only)
	pub async fn check_images(&self, study_id:impl Display, mut images:HashSet<String>) -> (u32, u32, u32) {
		match self.get_json(format!("/studies/{study_id}/instances")).await{
			Err(e) => {
				println!("{e}");
				(0,0,0)
			},
			Ok(Some(v)) if v.is_array() => {
				let ids:Vec<_>= v.as_array().unwrap().into_iter()
					.map(|v|v.as_object().unwrap())
					.map(|o|o.get("id").unwrap())
					.map(|v|v.as_str().unwrap())
					.collect();
				let (mut images_found, mut images_on_db_only) = (0, 0);
				for id in ids {
					if images.remove(id){ // image from the db was in requested image list
						images_found+=1;
					} else { images_on_db_only+=1 }
				}
				(images_found, images.len() as u32, images_on_db_only)
			}
			_ => (0,0,0)
		}
	}
}

/// Look in all given servers for the image with the given uid
/// Will return the first server where the image is found
pub async fn lookup(uid:impl Display, table:impl Display, servers:Vec<Server>) -> Option<(Server,String)> {
	let mut jobs = JoinSet::new();
	for server in servers.into_iter().filter(|server| server.online) {
		let uid = uid.to_string();
		let table = table.to_string();
		jobs.spawn(async move {
			(server.clone(),server.lookup(uid,table).await)
		});
	}
	while let Some((server,r)) = jobs.join_next().await.transpose().unwrap(){
		if let Ok(Some((_,top))) = r
		{
			let top_id = top.as_object().expect("no top object")
				.get("id").and_then(|v|v.as_str()).expect("no id in object");
			return Some((server,top_id.to_string()));
		}
	}
	None
}