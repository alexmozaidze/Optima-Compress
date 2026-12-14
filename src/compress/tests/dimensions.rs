use crate::EncodingOptions;
use crate::compress::EncodeError;
use crate::compress::plan::{SourceSize, output_dimensions, prepare_options};
use crate::test_support::encoding_options;

fn dimensions(options: &EncodingOptions) -> Result<(u32, u32), EncodeError> {
    let prepared = prepare_options(options)?;
    let source = SourceSize {
        width: 16,
        height: 16,
    };
    output_dimensions(source, prepared.resolution)
}

#[test]
fn custom_resolutions_below_the_encoder_minimum_are_rejected() {
    let mut too_small = encoding_options("1");
    too_small.custom_width = "10".into();
    too_small.custom_height = "10".into();
    let error = dimensions(&too_small).expect_err("10x10 is too small");
    assert!(
        matches!(error, EncodeError::ResolutionTooSmall),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "Invalid compression options: The selected resolution is too small."
    );

    let mut fourteen = encoding_options("1");
    fourteen.custom_width = "14".into();
    fourteen.custom_height = "14".into();
    assert!(
        dimensions(&fourteen).is_err(),
        "14px is still below the encoder minimum"
    );

    let mut sixteen = encoding_options("1");
    sixteen.custom_width = "16".into();
    sixteen.custom_height = "16".into();
    assert_eq!(dimensions(&sixteen).expect("16x16 is supported"), (16, 16));

    let mut supported = encoding_options("1");
    supported.custom_width = "32".into();
    supported.custom_height = "32".into();
    assert_eq!(
        dimensions(&supported).expect("32x32 is supported"),
        (32, 32)
    );
}
