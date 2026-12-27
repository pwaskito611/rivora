use std::convert::Infallible;

use crate::Query;

/// A pipeline destination. Side effects belong here.
pub trait Sink<T> {
    type Error;

    /// Write one item to the destination.
    fn write(&mut self, item: T) -> Result<(), Self::Error>;

    /// Called once after the last item. Not called after a failure.
    fn finish(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<T> Sink<T> for Vec<T> {
    type Error = Infallible;

    fn write(&mut self, item: T) -> Result<(), Self::Error> {
        self.push(item);
        Ok(())
    }
}

impl<T: 'static> Query<T> {
    /// Write every item to a sink and return the number written.
    pub fn drain_into<S: Sink<T>>(self, sink: &mut S) -> Result<usize, S::Error> {
        let mut written = 0;
        for item in self.execute_lazy() {
            sink.write(item)?;
            written += 1;
        }
        sink.finish()?;
        Ok(written)
    }
}
