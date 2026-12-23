mod findings;
mod generate;
mod golang;
mod hints;
mod json;
mod names;
mod python;
mod schema;
mod sha256;
mod share;
mod tools;
mod typescript;
mod wire;

pub use findings::DEGRADING;
pub use python::KEYWORDS as PYTHON_KEYWORDS;
use tools::Refusal;
use wire::Request;

pub fn run(request: Vec<u8>) -> Result<String, String> {
    let read = wire::request(&request);
    drop(request);
    let answered = read.and_then(|request| match request {
        Request::Check(listed) => findings::check(listed),
        Request::Generate(request) => generate::generate(request),
    });
    answered.map_err(|Refusal(message)| message)
}
