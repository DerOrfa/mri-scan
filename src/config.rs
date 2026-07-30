use crate::servers::Server;
use crate::{scanners, servers, ConfigDlg, MainWindow, Scanner};
use appconfig::AppConfigManager;
use printers::get_default_printer;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use slint::{ComponentHandle, Model, SharedString, ToSharedString, VecModel};
use slint::LogicalSize;
use std::cell::RefCell;
use std::ops::Deref;
use std::path::PathBuf;
use std::rc::Rc;
use clap::builder::PossibleValue;
use clap::{Parser, ValueEnum};
use tracing::Level;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[derive(Clone)]
pub struct LogLevel(Level);

impl ValueEnum for LogLevel
{
	fn value_variants<'a>() -> &'a [Self]
	{
		&[
			LogLevel(Level::TRACE),
			LogLevel(Level::DEBUG),
			LogLevel(Level::INFO),
			LogLevel(Level::WARN),
			LogLevel(Level::ERROR)
		]
	}

	fn to_possible_value(&self) -> Option<PossibleValue> {
		let alias= self.0.to_string().to_lowercase();
		Some(PossibleValue::new(self.0.as_str()).alias(alias))
	}
}

#[derive(Parser)]
#[command(author, version, about, long_about = None)]
pub struct Cli {
	/// logging level
	#[arg(long, default_value = Level::WARN.as_str())]
	pub log_level:LogLevel,
	/// override config
	#[arg(long)]
	pub config: Option<PathBuf>,
}

#[derive(Default)]
pub struct ModelList<T>(pub Rc<VecModel<T>>);

#[derive(Deserialize, Serialize, Default)]
pub struct Config {
	pub selected_scanner:i32,
	pub selected_printer:String,
	pub window_size: (f32, f32),
	pub servers:ModelList<Server>,
	pub scanners:ModelList<Scanner>,
	pub blacklist:ModelList<SharedString>,
}

impl Config {
	pub fn setup(main_window: &MainWindow) -> AppConfigManager<Self>
	{
		let cli = Cli::parse();

		// setting up config
		let blacklist = ["warmup", "Siemens Service", "Service Patient"];
		let blacklist = ModelList(VecModel::from_iter(blacklist.into_iter().map(|s|s.to_shared_string())).into());
		let selected_printer = get_default_printer().map(|p|p.system_name).unwrap_or_default();
		let default_cfg = Config { window_size: (500., 400.), blacklist, selected_printer, ..Default::default() };

		let config_manager = if let Some(conf_file) = cli.config
			.map(std::fs::read_to_string).map(|v|v.map_err(|e|println!("{e}")).ok())
			.flatten()
		{
			let conf:Config = toml::from_str(&conf_file).map_err(|e|println!("{e}")).ok().unwrap_or(default_cfg);
			AppConfigManager::new(
				RefCell::new(conf).into(),
				env!("CARGO_CRATE_NAME"), // CRATE_BIN_NAME etc..,
				"cbs.mpg.de",
			)
		} else {
			let config_manager = AppConfigManager::new(
				RefCell::new(default_cfg).into(),
				env!("CARGO_CRATE_NAME"), // CRATE_BIN_NAME etc..,
				"cbs.mpg.de",
			);
			if let Err(e) = config_manager.load() {
				println!("Failed to load config {}", e);
			}
			config_manager
		};
		let size = config_manager.data().borrow_mut().window_size;
		main_window.window().set_size(LogicalSize{ width: size.0, height: size.1 });

		// setting up dialog
		let config_dlg = Rc::new(ConfigDlg::new().expect("Failed to create config Dlg"));
		let dlg = config_dlg.clone();
		main_window.on_config(move||dlg.show().expect("Failed to show config window"));

		servers::setup(config_dlg.clone(), config_manager.data().borrow());
		scanners::setup(config_dlg, config_manager.data().borrow());

		main_window.set_scanners(config_manager.borrow().scanners.0.clone().into());

		config_manager
	}
	fn parse() -> Cli {
		let ret = Cli::parse();

		#[cfg(windows)]
		let ansi = match ansi_term::enable_ansi_support() {
			Ok(_) => true,
			Err(e) => {
				eprintln!("Failed to enable ansi color support (error code {e})");
				false
			},
		};
		#[cfg(not(windows))]
		let ansi = true;

		let tracing = tracing_subscriber::registry();
		#[cfg(feature = "instrumentation")]
		let tracing = tracing.with(ConsoleLayer::builder().with_default_env().spawn());
		tracing.with(
			tracing_subscriber::fmt::layer()
				.with_ansi(ansi)
				.with_filter(LevelFilter::from_level(ret.log_level.0))
		)
			.init();
		ret
	}

}

impl<'de,T> Deserialize<'de> for ModelList<T> where T:Deserialize<'de> {
	fn deserialize<D>(deserializer: D) -> Result<Self, D::Error> where D: Deserializer<'de>	{
		let v:Vec<T> = Deserialize::deserialize(deserializer)?;
		Ok(ModelList(Rc::new(VecModel::from_iter(v.into_iter()))))
	}
}
impl<T> Serialize for ModelList<T> where T: Serialize + Clone + 'static {
	fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error> where S: Serializer
	{
		self.0.deref().iter().collect::<Vec<T>>().serialize(serializer)
	}
}
