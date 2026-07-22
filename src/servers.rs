use crate::{Config, MainWindow, Server, ServerSetup};
use async_compat::Compat;
use slint::{ComponentHandle, Model, VecModel};
use std::cell::Ref;
use std::rc::Rc;
use tokio::task::JoinSet;

async fn check_servers(model: Rc<VecModel<Server>>) {
	let mut set = JoinSet::new();
	for (svr,index) in model.iter().zip(0..){
		set.spawn(async move {
			match reqwest::get(svr.url.as_str()).await {
				Ok(_) => {
					let is_rudicom= reqwest::get(format!("{}/api/info",svr.url)).await
						.map(|res| res.status().is_success());
					(is_rudicom,index)
				},
				Err(e) => (Err(e),index)
			}
		});
	}
	for (r,index) in set.join_all().await{
		let mut data = model.row_data(index).unwrap();
		match r {
			Ok(is_rudicom) => {
				data.online = true;
				data.is_rudicom = is_rudicom;
			}
			Err(e) => {
				println!("{e}");
				data.online=false;
			}
		}
		model.set_row_data(index,data);
	}
}

pub fn setup(main_window: &MainWindow, conf: Ref<Config>) -> Result<Rc<VecModel<Server>>, slint::PlatformError> {
	let server_setup = Rc::new(ServerSetup::new()?);
	let srv= server_setup.clone();

	for (mut server,idx) in conf.servers.0.iter().zip(0usize..){
		server.online = false;
		conf.servers.0.set_row_data(idx,server);
	}

	let server_list = conf.servers.0.clone();

	let mdl = server_list.clone();
	server_setup.on_confirm(move|| {
		let mut server = srv.get_server();
		if let Some(pos) = mdl.iter().position(|s| s.id == server.id) {
			mdl.set_row_data(pos, server);
		} else {
			server.id = mdl.row_count() as i32;
			mdl.push(server);
		}
		slint::spawn_local(Compat::new(check_servers(mdl.clone()))).unwrap();
		srv.hide().unwrap()
	});
	let srv= server_setup.clone();
	server_setup.on_canceled(move || srv.hide().unwrap());

	main_window.set_servers(server_list.clone().into());
	slint::spawn_local(Compat::new(check_servers(server_list.clone()))).unwrap();

	let mdl = server_list.clone();
	main_window.on_edit_server(move|id| {
		if let Some(server) = mdl.iter().find(|s| s.id == id) {
			server_setup.set_server(server);
		} else {
			server_setup.set_server(Server{id,..Default::default()});
		}
		server_setup.show().unwrap()
	});
	
	Ok(server_list)
}