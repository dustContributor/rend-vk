use std::collections::HashMap;

use ash::vk::{self, Extent2D};
use indexmap::IndexMap;
use serde::Deserialize;

use super::state::*;
use crate::{UsedAsIndex, format, shader_resource::ResourceKind, texture::MipMap};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    pub targets: Vec<Target>,
    pub programs: Vec<Program>,
    pub passes: Vec<PipelineStep>,
    pub shared_state: HashMap<String, State>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub name: String,
    pub format: format::Format,
    pub width: U32OrF32,
    pub height: U32OrF32,
    #[serde(default = "Target::default_level")]
    pub level: u8,
}

impl Target {
    pub const fn default_level() -> u8 {
        1
    }
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum StrOrObj<T> {
    Obj(T),
    Str(String),
}

pub trait AttachmentFile {
    fn name(&self) -> &str;
    fn level(&self) -> StrOrObj<u8>;
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentOutput {
    pub name: String,
    #[serde(default = "AttachmentOutput::default_level")]
    pub level: u8,
}

impl AttachmentOutput {
    pub const fn default_level() -> u8 {
        0
    }
}

impl AttachmentFile for AttachmentOutput {
    fn name(&self) -> &str {
        &self.name
    }

    fn level(&self) -> StrOrObj<u8> {
        StrOrObj::Obj(self.level)
    }
}

impl StrOrObj<AttachmentOutput> {
    pub fn get(&self) -> AttachmentOutput {
        match self {
            StrOrObj::Str(s) => AttachmentOutput {
                name: s.to_string(),
                level: AttachmentOutput::default_level(),
            },
            StrOrObj::Obj(s) => s.clone(),
        }
    }
}

impl StrOrObj<u8> {
    pub fn get(&self) -> u8 {
        match self {
            StrOrObj::Str(s) => match MipMap::is_all_levels_name(s) {
                true => MipMap::ALL_LEVELS_VALUE,
                false => panic!("{} is an invalid mip map level!", s),
            },
            StrOrObj::Obj(s) => *s,
        }
    }
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInput {
    pub name: String,
    pub sampler: DescOption<Sampler>,
    #[serde(default = "AttachmentInput::default_level")]
    pub level: StrOrObj<u8>,
}

impl AttachmentInput {
    pub fn default_level() -> StrOrObj<u8> {
        StrOrObj::Str(MipMap::ALL_LEVELS_NAME.to_string())
    }
}

impl AttachmentFile for AttachmentInput {
    fn name(&self) -> &str {
        &self.name
    }

    fn level(&self) -> StrOrObj<u8> {
        self.level.clone()
    }
}

impl StrOrObj<AttachmentInput> {
    pub fn get(&self) -> AttachmentInput {
        match self {
            StrOrObj::Str(s) => AttachmentInput {
                name: s.to_string(),
                level: AttachmentInput::default_level(),
                sampler: DescOption::Predefined(OptionPredefined::Default),
            },
            StrOrObj::Obj(s) => s.clone(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct Sampler {
    pub filter: Filtering,
    pub wrap_mode: WrapMode,
    pub compare_func: CompareFunc,
    #[serde(default = "Sampler::default_anisotropy")]
    pub anisotropy: u8,
}

impl Sampler {
    fn default_anisotropy() -> u8 {
        1
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PipelineStep {
    Render(RenderPass),
    Blit(BlitPass),
    Include(IncludePass),
}

impl PipelineStep {
    pub fn is_disabled(&self) -> bool {
        match self {
            PipelineStep::Render(p) => p.is_disabled,
            PipelineStep::Blit(p) => p.is_disabled,
            PipelineStep::Include(p) => p.is_disabled,
        }
    }
    pub fn name(&self) -> &str {
        match self {
            PipelineStep::Render(p) => &p.name,
            PipelineStep::Blit(p) => &p.name,
            PipelineStep::Include(p) => &p.name,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludePass {
    pub name: String,
    #[serde(default)]
    pub is_disabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderPass {
    pub name: String,
    pub program: String,
    #[serde(default)]
    pub batch_parent_id: u32,
    pub depth_stencil: Option<String>,
    pub batch: crate::render_task::TaskKind,
    pub outputs: Vec<StrOrObj<AttachmentOutput>>,
    pub inputs: Vec<StrOrObj<AttachmentInput>>,
    pub per_pass_updaters: Vec<UpdaterKind>,
    pub per_instance_updaters: Vec<UpdaterKind>,
    pub per_pass_constant: Option<IndexMap<String, f32>>,
    pub state: BaseState,
    #[serde(default)]
    pub is_disabled: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct BlitRect {
    pub x: U32OrF32,
    pub y: U32OrF32,
    pub width: U32OrF32,
    pub height: U32OrF32,
}

impl BlitRect {
    pub fn to_vk(&self, target_extent: Extent2D) -> [vk::Offset3D; 2] {
        [
            vk::Offset3D {
                z: 0,
                x: self.x.scale_for_offset(target_extent.width),
                y: self.y.scale_for_offset(target_extent.height),
            },
            vk::Offset3D {
                z: 1,
                x: self.width.scale_for_offset(target_extent.width),
                y: self.height.scale_for_offset(target_extent.height),
            },
        ]
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(Copy, Clone)]
pub enum BlitAttribute {
    Color,
    Depth,
    Stencil,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlitPass {
    pub name: String,
    pub input: StrOrObj<AttachmentOutput>,
    pub input_rect: BlitRect,
    pub output: StrOrObj<AttachmentOutput>,
    pub output_rect: BlitRect,
    pub filter: Filtering,
    pub attributes: Vec<BlitAttribute>,
    #[serde(default)]
    pub is_disabled: bool,
}

impl BlitPass {
    pub fn to_vk(
        &self,
        src_extent: Extent2D,
        dst_extent: Extent2D,
        src_level: u8,
        dst_level: u8,
    ) -> vk::ImageBlit {
        let aspect_flags = self
            .attributes
            .iter()
            .map(|e| match e {
                BlitAttribute::Color => vk::ImageAspectFlags::COLOR,
                BlitAttribute::Depth => vk::ImageAspectFlags::DEPTH,
                BlitAttribute::Stencil => vk::ImageAspectFlags::STENCIL,
            })
            .reduce(|acc, e| acc | e)
            .expect("missing attributes to blit!");
        let subresource = |mip_level: u8| vk::ImageSubresourceLayers {
            mip_level: mip_level as u32,
            base_array_layer: 0,
            layer_count: 1,
            aspect_mask: aspect_flags,
        };
        vk::ImageBlit {
            dst_subresource: subresource(dst_level),
            src_subresource: subresource(src_level),
            // The rects are fractions of the extents handed in, so the caller passes the extent
            // of the *named mip*, not the base extent.
            src_offsets: self.input_rect.to_vk(src_extent),
            dst_offsets: self.output_rect.to_vk(dst_extent),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(Copy, Clone)]
pub enum UpdaterKind {
    Transform = 0,
    Material = 1,
    DirLight = 2,
    Frustum = 3,
    ViewRay = 4,
    PointLight = 5,
    SpotLight = 6,
    Joint = 7,
    Sky = 8,
    StaticShadow = 9,
    TransformExtra = 10,
    View = 11,
    Timing = 12,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum BaseState {
    State(State),
    Reference(ReferenceState),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceState {
    pub name: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub writing: DescOption<WriteDesc>,
    pub depth: DescOption<DepthDesc>,
    pub scissor: DescOption<ScissorDesc>,
    pub viewport: DescOption<ViewportDesc>,
    pub stencil: DescOption<StencilDesc>,
    pub triangle: DescOption<TriangleDesc>,
    pub blending: DescOption<BlendDesc>,
    pub clearing: DescOption<ClearDesc>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: String,
    #[serde(default)]
    pub vertex: String,
    #[serde(default)]
    pub fragment: String,
    #[serde(default)]
    pub geometry: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct StencilDesc {
    pub func: CompareFunc,
    pub ref_value: u32,
    pub read_mask: u32,
    pub fail_op: StencilFunc,
    pub depth_fail_op: StencilFunc,
    pub pass_op: StencilFunc,
    #[serde(skip)]
    pub disabled: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct ScissorDesc {
    #[serde(default = "U32OrF32::zero")]
    pub x: U32OrF32,
    #[serde(default = "U32OrF32::zero")]
    pub y: U32OrF32,
    pub width: U32OrF32,
    pub height: U32OrF32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct ViewportDesc {
    #[serde(default = "U32OrF32::zero")]
    pub x: U32OrF32,
    #[serde(default = "U32OrF32::zero")]
    pub y: U32OrF32,
    pub width: U32OrF32,
    pub height: U32OrF32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct DepthDesc {
    pub func: CompareFunc,
    pub range_start: f32,
    pub range_end: f32,
    pub testing: bool,
    pub clamping: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct TriangleDesc {
    pub front_face: WindingOrder,
    pub cull_face: PolygonFace,
    pub polygon_mode: PolygonMode,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct WriteDesc {
    pub color_mask: u32,
    pub depth: bool,
    pub stencil: bool,
}
impl WriteDesc {
    pub fn depth_or_stencil(self) -> bool {
        self.depth || self.stencil
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct BlendDesc {
    #[serde(skip)]
    pub disabled: bool,
    pub src_factor: BlendFactor,
    pub dst_factor: BlendFactor,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[derive(Copy, Clone)]
pub struct ClearDesc {
    pub color: Option<u32>,
    pub depth: Option<f32>,
    pub stencil: Option<u32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(Copy, Clone, Eq, PartialEq, Hash, strum_macros::Display)]
#[repr(u8)]
pub enum Filtering {
    Linear,
    Nearest,
}

const MAX_FILTERING: u8 = Filtering::Nearest.to_u8();
impl UsedAsIndex<MAX_FILTERING> for Filtering {}

impl Filtering {
    pub fn to_vk(self) -> vk::Filter {
        match self {
            Self::Linear => vk::Filter::LINEAR,
            Self::Nearest => vk::Filter::NEAREST,
        }
    }
    pub fn to_vk_mip_map(self) -> vk::SamplerMipmapMode {
        match self {
            Self::Linear => vk::SamplerMipmapMode::LINEAR,
            Self::Nearest => vk::SamplerMipmapMode::NEAREST,
        }
    }

    pub const fn of_u8(v: u8) -> Self {
        if v > Self::MAX_VALUE {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v) }
        }
    }

    pub const fn of_u32(v: u32) -> Self {
        if v > (Self::MAX_VALUE as u32) {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v as u8) }
        }
    }

    pub const fn to_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(Copy, Clone, Eq, PartialEq, Hash, strum_macros::Display)]
#[repr(u8)]
pub enum WrapMode {
    Repeat,
    MirroredRepeat,
    ClampToEdge,
}

const MAX_WRAP_MODE: u8 = WrapMode::ClampToEdge.to_u8();
impl crate::UsedAsIndex<MAX_WRAP_MODE> for WrapMode {}

impl WrapMode {
    pub fn to_vk(self) -> vk::SamplerAddressMode {
        match self {
            Self::ClampToEdge => vk::SamplerAddressMode::CLAMP_TO_EDGE,
            Self::Repeat => vk::SamplerAddressMode::REPEAT,
            Self::MirroredRepeat => vk::SamplerAddressMode::MIRRORED_REPEAT,
        }
    }

    pub const fn of_u8(v: u8) -> Self {
        if v > Self::MAX_VALUE {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v) }
        }
    }

    pub const fn of_u32(v: u32) -> Self {
        if v > (Self::MAX_VALUE as u32) {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v as u8) }
        }
    }

    pub const fn to_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[derive(Copy, Clone, Eq, PartialEq, Hash, strum_macros::Display)]
#[repr(u8)]
pub enum CompareFunc {
    None,
    Always,
    Never,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

const MAX_COMPARE_FUNC: u8 = CompareFunc::NotEqual.to_u8();
impl crate::UsedAsIndex<MAX_COMPARE_FUNC> for CompareFunc {}

impl CompareFunc {
    pub fn to_vk(self) -> vk::CompareOp {
        match self {
            CompareFunc::Never => vk::CompareOp::NEVER,
            CompareFunc::Less => vk::CompareOp::LESS,
            CompareFunc::Equal => vk::CompareOp::EQUAL,
            CompareFunc::LessOrEqual => vk::CompareOp::LESS_OR_EQUAL,
            CompareFunc::Greater => vk::CompareOp::GREATER,
            CompareFunc::NotEqual => vk::CompareOp::NOT_EQUAL,
            CompareFunc::GreaterOrEqual => vk::CompareOp::GREATER_OR_EQUAL,
            CompareFunc::Always => vk::CompareOp::ALWAYS,
            CompareFunc::None => panic!("'none' is a marker unsupported compare func!"),
        }
    }

    pub const fn of_u8(v: u8) -> Self {
        if v > Self::MAX_VALUE {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v) }
        }
    }

    pub const fn of_u32(v: u32) -> Self {
        if v > (Self::MAX_VALUE as u32) {
            panic!()
        } else {
            unsafe { std::mem::transmute::<u8, Self>(v as u8) }
        }
    }

    pub const fn to_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Copy, Clone, Deserialize)]
#[serde(untagged)]
pub enum U32OrF32 {
    U32(u32),
    F32(f32),
}

impl U32OrF32 {
    pub fn scale(self, size: f32) -> f32 {
        match self {
            U32OrF32::U32(v) => v as f32,
            U32OrF32::F32(v) => size * v,
        }
    }

    pub fn scale_for_extent(self, size: u32) -> u32 {
        self.scale(size as f32).ceil() as u32
    }

    pub fn scale_for_offset(self, size: u32) -> i32 {
        let scaled = self.scale(size as f32);
        let scaled = if scaled < 0.0 {
            scaled.floor()
        } else {
            scaled.ceil()
        };
        return scaled as i32;
    }

    pub fn scale_for_attachment(self, internal_size: u32, external_size: u32) -> u32 {
        /*
         * Consider negative relative values as refering to the external resolution, ie, the desktop's.
         * Whereas positive values refer to the internal resolution, ie, the one we will be rendering at.
         */
        match self {
            U32OrF32::U32(v) => v,
            U32OrF32::F32(v) => ((if v < 0.0 {
                external_size
            } else {
                internal_size
            }) as f32
                * v)
                .abs()
                .ceil() as u32,
        }
    }

    fn zero() -> Self {
        U32OrF32::U32(0)
    }
}

const DEFAULT_DEPTH_CLEAR_VALUE: f32 = 0.0;
const DEFAULT_STENCIL_CLEAR_VALUE: u32 = 0;
const DEFAULT_COLOR_CLEAR_VALUE: u32 = 0;

impl UpdaterKind {
    pub const fn to_resource_kind(self) -> ResourceKind {
        ResourceKind::of_u32(self as u32)
    }
}

impl Predefined<Sampler> for Sampler {
    fn def() -> Sampler {
        Self {
            anisotropy: 1,
            compare_func: CompareFunc::None,
            filter: Filtering::Linear,
            wrap_mode: WrapMode::ClampToEdge,
        }
    }
}

impl Predefined<TriangleDesc> for TriangleDesc {
    fn def() -> TriangleDesc {
        Self {
            front_face: WindingOrder::Ccw,
            cull_face: PolygonFace::Back,
            polygon_mode: PolygonMode::Fill,
        }
    }
}

impl Predefined<ScissorDesc> for ScissorDesc {
    fn def() -> ScissorDesc {
        Self {
            x: U32OrF32::U32(0),
            y: U32OrF32::U32(0),
            width: U32OrF32::F32(1.0),
            height: U32OrF32::F32(1.0),
        }
    }
}

impl Predefined<ViewportDesc> for ViewportDesc {
    fn def() -> ViewportDesc {
        Self {
            x: U32OrF32::U32(0),
            y: U32OrF32::U32(0),
            width: U32OrF32::F32(1.0),
            height: U32OrF32::F32(1.0),
        }
    }
}

impl Predefined<StencilDesc> for StencilDesc {
    fn no() -> StencilDesc {
        Self {
            func: CompareFunc::Always,
            ref_value: 0,
            read_mask: 1,
            fail_op: StencilFunc::Keep,
            depth_fail_op: StencilFunc::Keep,
            pass_op: StencilFunc::Keep,
            disabled: true,
        }
    }
}

impl Predefined<DepthDesc> for DepthDesc {
    fn def() -> DepthDesc {
        Self {
            func: CompareFunc::GreaterOrEqual,
            range_start: 1.0,
            range_end: 0.0,
            testing: true,
            clamping: false,
        }
    }

    fn no() -> DepthDesc {
        Self {
            testing: false,
            ..Self::def()
        }
    }
}

impl Predefined<BlendDesc> for BlendDesc {
    fn yes() -> BlendDesc {
        Self {
            disabled: false,
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
        }
    }
    fn no() -> BlendDesc {
        BlendDesc {
            disabled: true,
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
        }
    }
}

impl Predefined<ClearDesc> for ClearDesc {
    fn def() -> ClearDesc {
        Self {
            color: Some(DEFAULT_COLOR_CLEAR_VALUE),
            depth: Some(DEFAULT_DEPTH_CLEAR_VALUE),
            stencil: None,
        }
    }
    fn yes() -> ClearDesc {
        Self {
            color: Some(DEFAULT_COLOR_CLEAR_VALUE),
            depth: Some(DEFAULT_DEPTH_CLEAR_VALUE),
            stencil: Some(DEFAULT_STENCIL_CLEAR_VALUE),
        }
    }
    fn no() -> ClearDesc {
        Self {
            color: None,
            depth: None,
            stencil: None,
        }
    }
}

impl Predefined<WriteDesc> for WriteDesc {
    fn def() -> WriteDesc {
        Self {
            color_mask: 0xFFFFFFFF,
            depth: true,
            stencil: false,
        }
    }
    fn yes() -> WriteDesc {
        Self {
            color_mask: 0xFFFFFFFF,
            depth: true,
            stencil: true,
        }
    }
    fn no() -> WriteDesc {
        Self {
            color_mask: 0,
            depth: false,
            stencil: false,
        }
    }
}

pub trait Predefined<T> {
    fn def() -> T {
        panic!("{}::def::invalid", std::any::type_name::<T>())
    }
    fn yes() -> T {
        panic!("{}::yes::invalid", std::any::type_name::<T>())
    }
    fn no() -> T {
        panic!("{}::no::invalid", std::any::type_name::<T>())
    }
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum DescOption<T> {
    Predefined(OptionPredefined),
    Specific(String),
    Configured(T),
}

#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OptionPredefined {
    Default,
    No,
    Yes,
}

pub trait DescHandler<T>
where
    T: Predefined<T>,
{
    fn handle_specific(desc: &String) -> T {
        panic!(
            "{}::handle_specific::invalid({})",
            std::any::type_name::<T>(),
            desc
        )
    }
    fn handle_option(desc: DescOption<T>) -> T {
        match desc {
            DescOption::Predefined(v) => match v {
                OptionPredefined::Default => T::def(),
                OptionPredefined::No => T::no(),
                OptionPredefined::Yes => T::yes(),
            },
            DescOption::Specific(v) => Self::handle_specific(&v),
            DescOption::Configured(v) => v,
        }
    }
}

impl DescHandler<Sampler> for Pipeline {
    // Empty.
}

impl DescHandler<StencilDesc> for Pipeline {
    // Empty.
}

impl DescHandler<WriteDesc> for Pipeline {
    fn handle_specific(desc: &String) -> WriteDesc {
        match desc.as_str() {
            "COLOR" => WriteDesc {
                color_mask: 0xFFFFFFFF,
                depth: false,
                stencil: false,
            },
            "DEPTH" => WriteDesc {
                color_mask: 0,
                depth: true,
                stencil: false,
            },
            "STENCIL" => WriteDesc {
                color_mask: 0,
                depth: false,
                stencil: true,
            },
            _ => panic!("invalid {desc}"),
        }
    }
}
impl DescHandler<TriangleDesc> for Pipeline {
    // Empty.
}

impl DescHandler<BlendDesc> for Pipeline {
    // Empty.
}

impl DescHandler<DepthDesc> for Pipeline {
    fn handle_specific(desc: &String) -> DepthDesc {
        match desc.as_str() {
            "CLAMP" => DepthDesc {
                clamping: true,
                ..DepthDesc::def()
            },
            _ => panic!("invalid {desc}"),
        }
    }
}

impl DescHandler<ScissorDesc> for Pipeline {
    // Empty.
}

impl DescHandler<ViewportDesc> for Pipeline {
    // Empty.
}

impl DescHandler<ClearDesc> for Pipeline {
    fn handle_specific(desc: &String) -> ClearDesc {
        match desc.as_str() {
            "COLOR" => ClearDesc {
                color: Some(DEFAULT_COLOR_CLEAR_VALUE),
                depth: None,
                stencil: None,
            },
            "DEPTH" => ClearDesc {
                color: None,
                depth: Some(DEFAULT_DEPTH_CLEAR_VALUE),
                stencil: None,
            },
            "STENCIL" => ClearDesc {
                color: None,
                depth: None,
                stencil: Some(DEFAULT_STENCIL_CLEAR_VALUE),
            },
            _ => panic!("invalid {desc}"),
        }
    }
}

impl BlendDesc {
    pub fn to_vk(&'_ self) -> vk::PipelineColorBlendStateCreateInfo<'_> {
        vk::PipelineColorBlendStateCreateInfo::default().logic_op_enable(false)
    }

    pub fn to_attachment_states(
        &self,
        attachment_count: u32,
    ) -> Vec<vk::PipelineColorBlendAttachmentState> {
        (0..attachment_count)
            .map(|_| vk::PipelineColorBlendAttachmentState {
                blend_enable: if self.disabled { 0 } else { 1 },
                src_color_blend_factor: self.src_factor.to_vk(),
                dst_color_blend_factor: self.dst_factor.to_vk(),
                color_blend_op: vk::BlendOp::ADD,
                src_alpha_blend_factor: vk::BlendFactor::ZERO,
                dst_alpha_blend_factor: vk::BlendFactor::ZERO,
                alpha_blend_op: vk::BlendOp::ADD,
                // TODO: Apply writing.color_mask ?
                color_write_mask: vk::ColorComponentFlags::R
                    | vk::ColorComponentFlags::G
                    | vk::ColorComponentFlags::B
                    | vk::ColorComponentFlags::A,
            })
            .collect()
    }
}

impl StencilDesc {
    pub fn to_vk(&self) -> vk::StencilOpState {
        vk::StencilOpState {
            fail_op: self.fail_op.to_vk(),
            pass_op: self.pass_op.to_vk(),
            depth_fail_op: self.depth_fail_op.to_vk(),
            compare_op: self.func.to_vk(),
            compare_mask: self.read_mask,
            reference: self.ref_value,
            ..Default::default()
        }
    }
}

impl DepthDesc {
    pub fn to_vk(
        &'_ self,
        stencil: vk::StencilOpState,
        writing: &WriteDesc,
    ) -> vk::PipelineDepthStencilStateCreateInfo<'_> {
        vk::PipelineDepthStencilStateCreateInfo {
            depth_test_enable: if self.testing { 1 } else { 0 },
            depth_write_enable: if writing.depth { 1 } else { 0 },
            depth_compare_op: self.func.to_vk(),
            front: stencil,
            back: stencil,
            ..Default::default()
        }
    }
}

impl ViewportDesc {
    pub fn to_vk(&self, depth: &DepthDesc, target_extent: Extent2D) -> vk::Viewport {
        vk::Viewport {
            x: self.x.scale(target_extent.width as f32),
            y: self.y.scale(target_extent.height as f32),
            width: self.width.scale(target_extent.width as f32),
            height: self.height.scale(target_extent.height as f32),
            min_depth: depth.range_start.min(depth.range_end),
            max_depth: depth.range_start.max(depth.range_end),
        }
    }
}

impl ScissorDesc {
    pub fn to_vk(&self, target_extent: Extent2D) -> vk::Rect2D {
        vk::Rect2D {
            offset: vk::Offset2D {
                x: self.x.scale_for_offset(target_extent.width),
                y: self.y.scale_for_offset(target_extent.height),
            },
            extent: Pipeline::extent_of(self.width, self.height, target_extent),
        }
    }
}

impl ClearDesc {
    pub fn to_vk_color(&self) -> Option<vk::ClearValue> {
        self.color.map(|e| vk::ClearValue {
            color: vk::ClearColorValue {
                // Convoluted way to separate a RGBA u32 into a vec4
                float32: e
                    .to_ne_bytes()
                    .into_iter()
                    .map(|v| {
                        /* Explicit de-reference otherwise rust-analyzer complains. Compiles fine either way */
                        let v: u8 = v;
                        (v as f32) / 255.0
                    })
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap(),
            },
        })
    }

    pub fn to_vk_depth_stencil(&self) -> Option<vk::ClearValue> {
        if self.depth.is_some() || self.stencil.is_some() {
            Some(vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: self.depth.unwrap_or(0.0),
                    stencil: self.stencil.unwrap_or(0),
                },
            })
        } else {
            None
        }
    }
}

impl TriangleDesc {
    pub fn to_vk(&'_ self, depth_desc: DepthDesc) -> vk::PipelineRasterizationStateCreateInfo<'_> {
        vk::PipelineRasterizationStateCreateInfo {
            front_face: self.front_face.to_vk(),
            cull_mode: self.cull_face.to_vk(),
            polygon_mode: self.polygon_mode.to_vk(),
            line_width: 1.0,
            depth_clamp_enable: if depth_desc.clamping { 1 } else { 0 },
            ..Default::default()
        }
    }
}
