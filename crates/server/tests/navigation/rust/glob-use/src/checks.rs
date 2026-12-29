// entry: rust.imp.glob-use
//
// An attribute in an inline module can add items only there.
pub fn check() {}

#[cfg(test)]
mod tests {
    macro_rules! noop {
        () => {};
    }
    noop!();

    #[tokio::test]
    async fn runs() {}
}
