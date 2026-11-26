//! Drive bounded fixtures through the public VM protocol under collection.
use rill_runtime::{
    Engine, Error, Progress,
    host::{Request, Response},
};

/// Collect at each yield and hand every host effect to the fixture.
///
/// # Errors
/// Returns language failures from evaluation or resumption.
///
/// # Panics
/// A waiting VM must own a host request.
pub fn drive(
    engine: &mut Engine,
    fuel: usize,
    mut reply: impl FnMut(Request) -> Response,
) -> Result<(), Error> {
    loop {
        match engine.step(fuel)? {
            Progress::Complete => return Ok(()),
            Progress::Yielded => engine.collect(),
            Progress::Waiting => {
                let request = engine.take_request().expect("pending host request");
                engine.collect();
                engine.resume(Ok(reply(request)))?;
            }
        }
    }
}

/// Complete an entry that performs no host effects.
///
/// # Errors
/// Returns the evaluated entry's error.
///
/// # Panics
/// Any requested host effect fails the fixture.
pub fn pure(engine: &mut Engine, fuel: usize) -> Result<(), Error> {
    drive(engine, fuel, |request| {
        panic!("unexpected effect {request:?}")
    })
}

/// Supply native bytes to a fixed fixture via its single `args ()` call.
///
/// # Errors
/// Returns the evaluated entry's error.
///
/// # Panics
/// The entry must request its arguments exactly once and perform no other effect.
pub fn with_args(engine: &mut Engine, fuel: usize, args: Vec<Vec<u8>>) -> Result<(), Error> {
    let mut args = Some(args);
    let result = drive(engine, fuel, |request| {
        assert!(
            matches!(request, Request::Args),
            "unexpected effect {request:?}"
        );
        Response::Arguments(args.take().expect("fixture requested its arguments twice"))
    });
    assert!(args.is_none(), "fixture did not consume the input");
    result
}
