use super::EncodeError;
use super::options::ResolutionRequest;

const MIN_OUTPUT_DIMENSION: u32 = 16;

#[derive(Debug, Clone, Copy)]
pub(in crate::compress) struct SourceSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy)]
struct PresetScale {
    source_width: u32,
    source_height: u32,
    preset_height: u32,
}

pub(in crate::compress) fn output_dimensions(
    source: SourceSize,
    request: ResolutionRequest,
) -> Result<(u32, u32), EncodeError> {
    if source.width == 0 || source.height == 0 {
        return Err(EncodeError::ResolutionMissing);
    }

    let (width, height) = match request {
        ResolutionRequest::PresetHeight(preset_height) => scaled_preset_dimensions(PresetScale {
            source_width: source.width,
            source_height: source.height,
            preset_height,
        }),
        ResolutionRequest::Bounded {
            maximum_width,
            maximum_height,
        } => {
            let scale =
                (maximum_width / source.width as f64).min(maximum_height / source.height as f64);
            (
                (source.width as f64 * scale).round() as u32,
                (source.height as f64 * scale).round() as u32,
            )
        }
    };
    let width = even_dimension(width)?;
    let height = even_dimension(height)?;
    let is_too_small = width < MIN_OUTPUT_DIMENSION || height < MIN_OUTPUT_DIMENSION;
    if is_too_small {
        return Err(EncodeError::ResolutionTooSmall);
    }

    Ok((width, height))
}

fn scaled_preset_dimensions(scale: PresetScale) -> (u32, u32) {
    let is_landscape = scale.source_width >= scale.source_height;
    if is_landscape {
        let width =
            scale.source_width as f64 * scale.preset_height as f64 / scale.source_height as f64;

        return (width.round() as u32, scale.preset_height);
    }
    let height =
        scale.source_height as f64 * scale.preset_height as f64 / scale.source_width as f64;

    (scale.preset_height, height.round() as u32)
}

fn even_dimension(value: u32) -> Result<u32, EncodeError> {
    if value < 2 {
        return Err(EncodeError::ResolutionTooSmall);
    }

    Ok(value - value % 2)
}
