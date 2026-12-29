use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use rayon::{ThreadPool, ThreadPoolBuilder};
use zune_core::colorspace::ColorSpace;
use zune_image::{image::Image, traits::OperationsTrait};
use zune_imageprocs::{
    flip::{Flip, FlipDirection},
    rotate::Rotate,
    transpose::Transpose,
};

#[derive(Clone, Debug, Default)]
pub struct ExifSummary {
    pub camera: Option<String>,
    pub focal_length: Option<String>,
    pub iso: Option<String>,
    pub shutter_speed: Option<String>,
}

#[derive(Debug)]
pub struct DecodedImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub file_size: u64,
    pub exif: ExifSummary,
}

struct ExifData {
    summary: ExifSummary,
    orientation: Option<u16>,
}

type DecodeMessage = (PathBuf, Result<DecodedImage, String>);

pub struct Loader {
    pool: ThreadPool,
    tx: mpsc::Sender<DecodeMessage>,
    rx: mpsc::Receiver<DecodeMessage>,
    pending: HashSet<PathBuf>,
    wanted: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    cache: HashMap<PathBuf, Arc<DecodedImage>>,
}

impl Loader {
    pub fn new() -> Result<Self, rayon::ThreadPoolBuildError> {
        let pool = ThreadPoolBuilder::new()
            .num_threads(2)
            .thread_name(|i| format!("macview-decode-{i}"))
            .build()?;
        let (tx, rx) = mpsc::channel();
        Ok(Self {
            pool,
            tx,
            rx,
            pending: HashSet::new(),
            wanted: HashSet::new(),
            failed: HashSet::new(),
            cache: HashMap::new(),
        })
    }

    pub fn request_window(&mut self, files: &[PathBuf], current: usize) {
        self.wanted.clear();
        if files.is_empty() || current >= files.len() {
            self.cache.clear();
            return;
        }

        let start = current.saturating_sub(1);
        let end = (current + 2).min(files.len().saturating_sub(1));
        for path in files.iter().take(end + 1).skip(start) {
            self.wanted.insert(path.clone());
        }
        self.cache.retain(|path, _| self.wanted.contains(path));

        // Request the selected image first, then its pre-fetch neighbors.
        let order = [
            Some(current),
            current.checked_sub(1),
            current.checked_add(1),
            current.checked_add(2),
        ];
        for index in order.into_iter().flatten() {
            let Some(path) = files.get(index) else {
                continue;
            };
            if self.cache.contains_key(path)
                || self.failed.contains(path)
                || !self.pending.insert(path.clone())
            {
                continue;
            }

            let path = path.clone();
            let tx = self.tx.clone();
            self.pool.spawn(move || {
                let result =
                    decode_image(&path).map_err(|error| format!("{}: {error}", path.display()));
                let _ = tx.send((path, result));
            });
        }
    }

    pub fn poll(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        while let Ok((path, result)) = self.rx.try_recv() {
            self.pending.remove(&path);
            match result {
                Ok(image) if self.wanted.contains(&path) => {
                    self.failed.remove(&path);
                    self.cache.insert(path, Arc::new(image));
                }
                Ok(_) => {}
                Err(error) if self.wanted.contains(&path) => {
                    self.failed.insert(path);
                    errors.push(error);
                }
                Err(_) => {}
            }
        }
        errors
    }

    pub fn get(&self, path: &Path) -> Option<Arc<DecodedImage>> {
        self.cache.get(path).cloned()
    }

    pub fn has_failed(&self, path: &Path) -> bool {
        self.failed.contains(path)
    }
}

pub fn supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "tif" | "tiff" | "bmp" | "psd"
            )
        })
        .unwrap_or(false)
}

pub fn index_directory(selected: &Path) -> std::io::Result<Vec<PathBuf>> {
    let directory = selected
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    index_folder(directory)
}

pub fn index_folder(directory: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_file() && supported_image(&path) {
            files.push(path);
        }
    }
    files.sort_by(|left, right| {
        let left = left.file_name().unwrap_or_default().to_string_lossy();
        let right = right.file_name().unwrap_or_default().to_string_lossy();
        natord::compare_ignore_case(&left, &right).then_with(|| left.cmp(&right))
    });
    Ok(files)
}

fn decode_image(path: &Path) -> Result<DecodedImage, String> {
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    let exif = read_exif(path);
    let mut image = Image::open(path).map_err(|error| error.to_string())?;
    apply_exif_orientation(&mut image, exif.orientation)?;
    image
        .convert_color(ColorSpace::RGBA)
        .map_err(|error| error.to_string())?;

    let (width, height) = image.dimensions();
    let rgba = image
        .flatten_to_u8()
        .into_iter()
        .next()
        .ok_or_else(|| "decoder returned no image frame".to_owned())?;
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "image dimensions overflow".to_owned())?;
    if rgba.len() != expected_len {
        return Err(format!(
            "unexpected RGBA buffer size: got {}, expected {expected_len}",
            rgba.len()
        ));
    }

    Ok(DecodedImage {
        width,
        height,
        rgba,
        file_size: metadata.len(),
        exif: exif.summary,
    })
}

fn apply_exif_orientation(image: &mut Image, orientation: Option<u16>) -> Result<(), String> {
    let operation = |result: Result<(), zune_image::errors::ImageErrors>| {
        result.map_err(|error| error.to_string())
    };
    match orientation {
        Some(2) => operation(Flip::new(FlipDirection::Horizontal).execute(image)),
        Some(3) => operation(Rotate::new(180.0).execute(image)),
        Some(4) => operation(Flip::new(FlipDirection::Vertical).execute(image)),
        Some(5) => operation(Transpose::new().execute(image)),
        Some(6) => operation(Rotate::new(90.0).execute(image)),
        Some(7) => {
            operation(Rotate::new(270.0).execute(image))?;
            operation(Flip::new(FlipDirection::Horizontal).execute(image))
        }
        Some(8) => operation(Rotate::new(270.0).execute(image)),
        _ => Ok(()),
    }
}

fn read_exif(path: &Path) -> ExifData {
    let Ok(file) = File::open(path) else {
        return ExifData {
            summary: ExifSummary::default(),
            orientation: None,
        };
    };
    let Ok(exif) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else {
        return ExifData {
            summary: ExifSummary::default(),
            orientation: None,
        };
    };

    let value = |tag| {
        exif.get_field(tag, exif::In::PRIMARY)
            .map(|field| field.display_value().with_unit(&exif).to_string())
    };
    let orientation = exif
        .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|field| match &field.value {
            exif::Value::Short(values) => values.first().copied(),
            _ => None,
        });
    ExifData {
        summary: ExifSummary {
            camera: value(exif::Tag::Model),
            focal_length: value(exif::Tag::FocalLength),
            iso: value(exif::Tag::PhotographicSensitivity),
            shutter_speed: value(exif::Tag::ExposureTime),
        },
        orientation,
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_exif_orientation, index_directory, index_folder, supported_image};
    use std::{
        fs,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };
    use zune_core::colorspace::ColorSpace;
    use zune_image::image::Image;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "macview-loader-test-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recognizes_supported_formats_case_insensitively() {
        for path in [
            "photo.JPG",
            "photo.png",
            "photo.webp",
            "photo.HEIC",
            "photo.tiff",
            "photo.bmp",
            "photo.psd",
        ] {
            assert!(supported_image(Path::new(path)), "{path}");
        }
        assert!(!supported_image(Path::new("notes.txt")));
    }

    #[test]
    fn exif_orientation_applies_quarter_turns_and_transpose() {
        for orientation in [5, 6, 7, 8] {
            let mut image = Image::from_u8(&[1, 2, 3, 4, 5, 6], 2, 3, ColorSpace::Luma);
            apply_exif_orientation(&mut image, Some(orientation)).unwrap();
            assert_eq!(image.dimensions(), (3, 2), "orientation {orientation}");
        }
    }

    #[test]
    fn folder_index_includes_supported_images_in_natural_order_only() {
        let directory = TestDirectory::new();
        for name in ["pic10.JPG", "pic2.jpg", "alpha.png", "notes.txt"] {
            fs::write(directory.0.join(name), []).unwrap();
        }
        fs::create_dir(directory.0.join("nested")).unwrap();
        fs::write(directory.0.join("nested/child.jpg"), []).unwrap();

        let indexed = index_folder(&directory.0).unwrap();
        let names = indexed
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(names, ["alpha.png", "pic2.jpg", "pic10.JPG"]);

        let indexed_from_file = index_directory(&directory.0.join("pic2.jpg")).unwrap();
        assert_eq!(indexed_from_file, indexed);
    }
}
