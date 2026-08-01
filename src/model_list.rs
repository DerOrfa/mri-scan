use slint::private_unstable_api::re_exports::ModelIterator;
use slint::{Model, ModelRc, ModelTracker, VecModel};
use std::any::Any;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::RwLock;
use tracing::error;

#[derive(Default,Clone)]
pub struct ModelList<T>{
	pub inner:Rc<VecModel<T>>,
	pub on_row:Rc<RwLock<Vec<Box<dyn Fn(usize,&T)>>>>
}
impl<T> ModelList<T> {
	pub fn new(inner:VecModel<T>)->Self{Self{inner:Rc::new(inner),on_row:Default::default()}}
	pub fn remove(&self, idx: usize) -> T where T:'static {self.inner.remove(idx)}
	pub fn push(&self, data: T) where T:'static {self.inner.push(data);}
	pub fn clear(&self) where T:'static {self.inner.clear();}
	pub fn on_update<F>(&mut self, f:F) where F:Fn(usize,&T) + 'static {
		if let Ok(mut on_row) = self.on_row.deref().write() {
			on_row.push(Box::new(f));
		} else {
			error!("Error registering on_update");
		}
	}
}

impl<T:Clone + 'static> Model for ModelList<T>{
	type Data = T;

	fn row_count(&self) -> usize { self.inner.row_count() }
	fn row_data(&self, row: usize) -> Option<Self::Data> { self.inner.row_data(row) }
	fn set_row_data(&self, row: usize, data: Self::Data) {
		self.inner.set_row_data(row,data.clone());
		for f in self.on_row.read().unwrap().iter() {
			f.deref()(row,&data);
		}
	}
	fn model_tracker(&self) -> &dyn ModelTracker { self.inner.model_tracker() }
	fn iter(&self) -> ModelIterator<'_, Self::Data>	where Self: Sized {self.inner.iter()}

	fn as_any(&self) -> &dyn Any { self.inner.as_any()	}
}

impl<T:Clone + 'static> Deref for ModelList<T> {
	type Target = VecModel<T>;

	fn deref(&self) -> &Self::Target {self.inner.deref()}
}

impl<T:Clone + 'static> Into<ModelRc<T>> for ModelList<T>{
	fn into(self) -> ModelRc<T> {self.inner.into()}
}
