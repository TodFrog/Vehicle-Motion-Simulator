//! One vehicle of the garage and its JSON file: what the user states, what is checked, and the photo.
use super::{base64, image};
use serde::{Deserialize, Serialize};
use vms_vehicle::{Input, Params, VehicleKind};

pub const NAME_LIMIT: usize = 64;
pub const NOTE_LIMIT: usize = 500;
const FORMAT: u32 = 1;
pub const FILE_LIMIT: u64 = 2 * 1024 * 1024;

/// Where the numbers come from, as stated by the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Unstated,
    Synthetic,
    Estimated,
    Published,
    Measured,
}

impl Source {
    pub const ALL: [Self; 5] = [
        Self::Unstated,
        Self::Synthetic,
        Self::Estimated,
        Self::Published,
        Self::Measured,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::Unstated => "구분하지 않음",
            Self::Synthetic => "합성 예시",
            Self::Estimated => "추정값",
            Self::Published => "공개 자료",
            Self::Measured => "직접 측정",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vehicle {
    pub name: String,
    pub source: Source,
    pub note: String,
    pub params: Params,
    /// PNG made by `image::import`.
    pub photo: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    name: String,
    source: Source,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    params: Params,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    photo_png_base64: Option<String>,
}

/// Trimmed name, or the reason why it cannot be used.
pub fn name(text: &str) -> Result<String, String> {
    let text = text.trim();
    let count = text.chars().count();
    if count == 0 {
        return Err("차 이름을 입력하세요.".into());
    }
    if count > NAME_LIMIT {
        return Err(format!("차 이름은 {NAME_LIMIT}자까지 쓸 수 있습니다."));
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
    {
        return Err("차 이름에는 / \\ : 와 줄바꿈 같은 제어문자를 쓸 수 없습니다.".into());
    }
    Ok(text.to_owned())
}

/// Names that a user would read as the same vehicle.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Checks the vehicle alone. The smallest step leaves the limits of a test to that test.
pub fn check_params(params: &Params) -> Result<(), String> {
    vms_vehicle::validate(params, &Input::default(), 1)
        .map_err(|e| format!("차량 제원을 사용할 수 없습니다: {e}"))
}

impl Vehicle {
    /// Checks every field and trims the texts.
    pub fn checked(mut self) -> Result<Self, String> {
        self.name = name(&self.name)?;
        self.note = self.note.trim().to_owned();
        if self.note.chars().count() > NOTE_LIMIT {
            return Err(format!("근거 메모는 {NOTE_LIMIT}자까지 쓸 수 있습니다."));
        }
        if self.note.chars().any(|c| c.is_control() && c != '\n') {
            return Err("근거 메모에는 제어문자를 쓸 수 없습니다.".into());
        }
        check_params(&self.params)?;
        if let Some(photo) = &self.photo {
            image::stored(photo)?;
        }
        Ok(self)
    }

    pub(super) fn encode(&self) -> Result<Vec<u8>, String> {
        let file = File {
            format: FORMAT,
            name: self.name.clone(),
            source: self.source,
            note: self.note.clone(),
            params: self.params,
            photo_png_base64: self.photo.as_deref().map(base64::encode),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        // Never write what could not be read back.
        if Self::decode(&bytes)? != *self {
            return Err("저장할 내용을 다시 읽었을 때 값이 달라집니다.".into());
        }
        Ok(bytes)
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (vehicle, photo) = Self::decode_texts(bytes)?;
        let photo = match photo {
            Some(text) => Some(base64::decode(&text).ok_or("사진 내용이 손상되었습니다.")?),
            None => None,
        };
        Self { photo, ..vehicle }.checked()
    }

    /// Everything but the photo, which is returned as it is stored. Only its header was checked.
    pub(super) fn decode_texts(bytes: &[u8]) -> Result<(Self, Option<String>), String> {
        if bytes.len() as u64 > FILE_LIMIT {
            return Err("차량 파일이 너무 큽니다.".into());
        }
        let file: File = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if file.format != FORMAT {
            return Err(format!("지원하지 않는 형식 {}입니다.", file.format));
        }
        let vehicle = Self {
            name: file.name,
            source: file.source,
            note: file.note,
            params: file.params,
            photo: None,
        }
        .checked()?;
        let head = |text: &String| {
            let head = text
                .get(..image::HEAD.div_ceil(3) * 4)
                .and_then(base64::decode);
            head.is_some_and(|head| image::may_be_stored(&head))
        };
        if !file.photo_png_base64.as_ref().is_none_or(head) {
            return Err("사진 내용이 손상되었습니다.".into());
        }
        Ok((vehicle, file.photo_png_base64))
    }

    pub fn kind(&self) -> VehicleKind {
        self.params.vehicle_kind()
    }
}
