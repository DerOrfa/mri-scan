use crate::servers::Server;
use futures::stream::poll_fn;
use futures::{Stream, StreamExt};
use reqwest::{Body, Response};
use serde::Deserialize;
use std::collections::HashSet;
use std::fmt::Display;
use std::pin::pin;
use tokio::task::JoinSet;
use tracing::error;

#[derive(Deserialize)]
#[allow(non_snake_case,unused_variables,dead_code)]
struct OrthancLookupReply
{
	ID: String,
	Path:String,
	Type:String,
}

fn extract_str(value:&serde_json::Value, path:impl IntoIterator<Item=&'static str>) -> Option<String>
{
	let mut path = path.into_iter();
	if let Some(p) = path.next(){
		extract_str(value.as_object()?.get(p)?,path)
	} else { value.as_str().map(str::to_string) }
}

impl Server {
	async fn get(&self,path:impl Display) -> reqwest::Result<Response> {
		let url = if self.is_rudicom{
			format!("{}/api{path}",self.url)
		} else { format!("{}{path}",self.url) };
		reqwest::get(url).await
	}
	async fn post(&self,path:impl Display, body:impl Into<Body>) -> reqwest::Result<Response> {
		let url = if self.is_rudicom{
			format!("{}/api{path}",self.url)
		} else { format!("{}{path}",self.url) };
		reqwest::Client::new().post(url).body(body).send().await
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
	async fn lookup(&self,uid:impl Display,table:impl Display) -> reqwest::Result<Option<(String,String)>> {
		let url = format!("/{table}/{uid}");
		if self.is_rudicom {
			match self.get_json(url).await{
				Ok(Some(_)) => {
					let top = self.get_json(format!("/{table}/{uid}/parents")).await?
						.and_then(|v| v.as_array().and_then(|v|v.last().cloned()))
						.expect("no parents")
						.as_object().expect("no object")
						.get("id").and_then(|v|v.as_str()).expect("no id").to_string();

					Ok(Some((uid.to_string(),top)))
				},
				Ok(None) => Ok(None),
				Err(e) => Err(e),
			}
		} else {
			let r = self.post("/tools/lookup", uid.to_string()).await?;
			if r.status().is_success(){
				if let Some(found) = r.json::<Vec<OrthancLookupReply>>().await?.pop()
				{
					let top= self.get_json(format!("{}/study",found.Path)).await?.expect("no parents")
						.as_object().expect("must be object")
						.get("ID").and_then(|v|v.as_str()).expect("no ID").to_string();
					Ok(Some((found.ID,top)))
				} else { Ok(None) }
			} else if r.status() == 404 {
				Ok(None)
			} else {
				r.error_for_status().map(|_| None)
			}
		}
	}

	/// check if images exist on db
	/// returns (images_found,images_missing,images_on_db_only)
	pub async fn check_images(&self, study_id:impl Display, mut images:HashSet<String>) -> (u32, u32, u32) {
		match self.get_json(format!("/studies/{study_id}/instances")).await{
			Err(e) => {
				error!("getting list of instances for study {study_id} failed ({e})");
				(0,0,0)
			},
			Ok(Some(v)) if v.is_array() => {
				let ids:Vec<_>= v.as_array().unwrap().into_iter()
					.map(|v|
							 extract_str(v,["id"])
								.or_else(||extract_str(v,["MainDicomTags","SOPInstanceUID"]))
								 .expect("no id")
					)
					.collect();
				let (mut images_found, mut images_on_db_only) = (0, 0);
				for id in ids {
					if images.remove(&id){ // image from the db was in requested image list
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
/// Will return all servers where the image is found
pub fn lookup(uid:impl Display, table:impl Display, servers:Vec<Server>) -> impl Stream<Item=(Server,String)>
{
	let mut jobs = JoinSet::new();
	for server in servers.into_iter().filter(|server| server.online) {
		let uid = uid.to_string();
		let table = table.to_string();
		jobs.spawn(async move {
			server.lookup(uid,table).await.ok().flatten().map(|(_,parent)|(server,parent))
		});
	}
	poll_fn(move |ctx|pin!(jobs.join_next()).poll(ctx))
		.filter_map(|r|async move {r.ok().flatten()})	
}