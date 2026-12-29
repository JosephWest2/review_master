// entry: rust.imp.glob-use
pub struct Badge;
//         ^ def badge

// An import in an inline module does not bind the name in this one.
#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::Badge;
}
