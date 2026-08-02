use crate::config::Config;
use futures::future::LocalBoxFuture;
use futures::FutureExt;
use serde::{Deserialize, Serialize};
use slint::{Model, ModelExt, SharedString, VecModel};
use std::cell::Ref;
use std::collections::HashMap;
use std::rc::Rc;
use async_compat::Compat;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tracing::warn;
use crate::{ConfigDlg, PeerEntry};
use crate::model_list::ModelList;

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct Server{
	pub name:SharedString,
	pub url:SharedString,
	pub is_rudicom:bool,
	pub online:bool,
}

#[derive(Clone,Default)]
pub struct ServerManager{
	servers: ModelList<Server>,
	check_buffer:Rc<Mutex<HashMap<usize,LocalBoxFuture<'static,reqwest::Result<bool>>>>>
}

impl ServerManager{
	pub fn new(conf: Ref<Config>) -> Self{
		let server_manager = ServerManager{ servers: conf.servers.clone(), ..Default::default() };
		for (mut server,idx) in server_manager.servers.iter().zip(0usize..){
			server.online = false;
			conf.servers.set_row_data(idx,server);
		}
		server_manager
	}
	pub fn clone_servers(&self) -> ModelList<Server>{self.servers.clone()}
	pub fn get(&self, idx:usize) -> Server {
		self.servers.row_data(idx).expect("Invalid server index")
	}
	pub fn set(&self, idx:usize, svr:Server) {
		self.servers.set_row_data(idx,svr)
	}
	pub async fn check_server(self, idx:usize){
		let mut server = self.servers.row_data(idx).expect("Invalid index");
		// start the request possibly throwing away any already waiting one
		self.check_buffer.lock().await.insert(idx, Self::inner_check(server.url.to_string()).boxed_local());
		match self.check_buffer.lock().await.get_mut(&idx).unwrap().await
		{
			Ok(is_rudicom) => {
				server.online = true;
				server.is_rudicom = is_rudicom;
			}
			Err(e) => {
				warn!("Failed probing {} ({e})",server.name);
				server.online=false;
			}
		}
		self.servers.set_row_data(idx,server);
	}
	async fn inner_check(url:String) -> Result<bool, reqwest::Error>{
		match reqwest::get(url.as_str()).await {
			Ok(_) => {
				reqwest::get(format!("{}/api/info",url)).await
					.map(|res| res.status().is_success())
			},
			Err(e) => Err(e)
		}
	}
	pub async fn check_all(self){
		let mut set = JoinSet::new();
		for (server,index) in self.servers.iter().zip(0..){
			set.spawn(async move {
				(Self::inner_check(server.url.to_string()).await,index)
			});
		}
		for (r,index) in set.join_all().await{
			let mut server = self.servers.row_data(index).unwrap();
			match r {
				Ok(is_rudicom) => {
					server.online = true;
					server.is_rudicom = is_rudicom;
				}
				Err(e) => {
					warn!("Failed probing {} ({e})",server.name);
					server.online=false;
				}
			}
			self.servers.set_row_data(index,server);
		}
	}
}

pub fn setup(config_dlg: Rc<ConfigDlg>, conf: Ref<Config>) {
	let server_manager = ServerManager::new(conf);
	let server_table = server_manager.clone_servers().map(|s|
		PeerEntry{data:Rc::new(VecModel::from_iter([s.name,s.url])).into(),online:s.online}
	);
	config_dlg.set_servers(Rc::new(server_table).into());

	let m = server_manager.clone();
	config_dlg.on_edit_server(move|row,col,val|{
		let mut server = m.get(row as usize);
		match col {
			0 => server.name = val,
			1 => server.url = val,
			_ => panic!("invalid col in server list")
		}
		m.set(row as usize, server);
		slint::spawn_local(Compat::new(m.clone().check_server(row as usize))).unwrap();
	});

	let servers= server_manager.clone_servers();
	config_dlg.on_remove_server(move|row|drop(servers.remove(row as usize)));

	let servers=server_manager.clone_servers();
	config_dlg.on_add_server(move||servers.push(Server::default()));

	let m = server_manager.clone();
	slint::spawn_local(Compat::new(m.check_all())).unwrap();
}
