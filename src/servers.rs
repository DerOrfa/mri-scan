use crate::{servers, Config, MainWindow, Server, ServerSetup};
use async_compat::Compat;
use slint::{ComponentHandle, Model, VecModel};
use std::cell::Ref;
use std::rc::Rc;
use tokio::task::JoinSet;

async fn check_servers(model: Rc<VecModel<Server>>) {
	let mut set = JoinSet::new();
	for (svr,index) in model.iter().zip(0..){
		set.spawn(async move {
			reqwest::get(svr.url.to_string()).await.map(|r|(r,index))
		});
	}
	for r in set.join_all().await{
		match r {
			Ok((_,index)) => {
				let mut data = model.row_data(index).unwrap();
				data.online=true;
				model.set_row_data(index,data);
			}
			Err(e) => {eprintln!("request error {}", e);}
		}
	}
}

pub fn setup(main_window: &MainWindow, conf: Ref<Config>) -> Result<(), slint::PlatformError> {
	let server_setup = Rc::new(ServerSetup::new()?);
	let srv= server_setup.clone();

	let server_list = conf.servers.0.clone();

	let mdl = server_list.clone();
	server_setup.on_confirm(move|| {
		let server = srv.get_server();
		if let Some(pos) = mdl.iter().position(|s| s.id == server.id) {
			mdl.set_row_data(pos, server);
		} else {
			mdl.push(server);
		}
		slint::spawn_local(Compat::new(servers::check_servers(mdl.clone()))).unwrap();
		srv.hide().unwrap()
	});
	let srv= server_setup.clone();
	server_setup.on_canceled(move || srv.hide().unwrap());

	main_window.set_servers(server_list.clone().into());
	slint::spawn_local(Compat::new(servers::check_servers(server_list.clone()))).unwrap();

	main_window.on_change_server(move|id| {
		if let Some(server) = server_list.iter().find(|s| s.id == id) {
			server_setup.set_server(server);
		} else {
			server_setup.set_server(Server::default());
		}
		server_setup.show().unwrap()
	});
	
	Ok(())
}