mod logic;
mod watermark;

#[macro_export]
macro_rules! tr {
    ($key:expr $(,)?) => {
        $key
    };
}

#[macro_export]
macro_rules! trf {
    ($key:expr $(, $name:ident = $value:expr),* $(,)?) => {{
        let mut s = $key.to_string();
        $(
            let name = stringify!($name);
            s = s.replace(&format!("{{{name}}}"), &$value.to_string());
        )*
        s
    }};
}

fn main() {}
