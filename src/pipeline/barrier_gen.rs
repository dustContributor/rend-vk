//! Image-barrier generation for the JSON pipeline.
//!
//! For every attachment use the generator walks the pass ring backwards, finds the role the
//! image played last (sampled input, rendered output, or a depth/stencil attachment that is only
//! tested), and emits the transition from that role's layout into the one the current pass needs.
//! `stage_access_for` turns a layout back into the stage/access pair that produced it, so the
//! source half of a barrier never has to guess from the pass's format.
//!
//!
//! Some barriers are generated for images that the pipeline does not actually set
//! up, solely to avoid VVL errors at runtime

use std::{collections::HashMap, ops::Range};

use ash::vk;

use crate::texture::MipMap;

use super::{
    attachment::Attachment,
    file::{
        AttachmentFile, BaseState, ClearDesc, DescHandler, Pipeline, PipelineStep, State,
        StencilDesc, Target, WriteDesc,
    },
};

#[derive(Clone, PartialEq, Eq)]
struct Image {
    name: String,
    level: u8,
}

impl Image {
    pub fn of_attachment(f: &impl super::file::AttachmentFile) -> Self {
        Self {
            level: f.level().get(),
            name: f.name().to_string(),
        }
    }

    pub fn is_default(&self) -> bool {
        self.name == Attachment::DEFAULT_NAME
    }
}

/// What a pass does with an attachment
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Read by the pass: sampled, or a depth/stencil attachment it only tests against.
    Read,
    /// Rendered or blitted into, including a depth/stencil clear or stencil op.
    Write,
}

impl Role {
    fn is_write(self) -> bool {
        matches!(self, Role::Write)
    }

    /// Layout the image is left in after this role.
    fn layout(self, is_blitting: bool) -> vk::ImageLayout {
        match (self, is_blitting) {
            (Role::Read, true) => vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            (Role::Read, false) => vk::ImageLayout::READ_ONLY_OPTIMAL,
            (Role::Write, true) => vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            (Role::Write, false) => vk::ImageLayout::ATTACHMENT_OPTIMAL,
        }
    }
}

#[derive(Clone)]
struct Pass {
    name: String,
    /// Reads: sampled inputs, plus a depth/stencil attachment the pass only tests
    inputs: Vec<Image>,
    /// Writes: render/blit outputs, plus a depth/stencil attachment the pass writes,
    /// like a clear load-op or stencil ops
    outputs: Vec<Image>,
    is_blitting: bool,
}

impl Pass {
    /// Role `(name, level)` plays in this pass, and the layout that role leaves behind.
    fn role_of(&self, name: &str, level: u8) -> Option<(Role, vk::ImageLayout)> {
        if self
            .inputs
            .iter()
            .any(|e| e.name == name && e.level == level)
        {
            return Some((Role::Read, Role::Read.layout(self.is_blitting)));
        }
        if self
            .outputs
            .iter()
            .any(|e| e.name == name && e.level == level)
        {
            return Some((Role::Write, Role::Write.layout(self.is_blitting)));
        }
        None
    }
}

#[derive(Clone)]
pub struct BarrierGen {
    passes: Vec<Pass>,
    levels_by_owner: HashMap<String, u8>,
}

#[derive(Default)]
struct BarrierEval {
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    already_issued: bool,
    keep_searching: bool,
}

impl BarrierEval {
    fn of(old_layout: vk::ImageLayout, new_layout: vk::ImageLayout) -> Self {
        Self {
            old_layout,
            new_layout,
            ..Default::default()
        }
    }

    fn already_issued() -> Self {
        Self {
            already_issued: true,
            ..Default::default()
        }
    }

    fn next_pass() -> Self {
        Self {
            keep_searching: true,
            ..Default::default()
        }
    }
}

impl BarrierGen {
    pub fn new(
        targets: &[Target],
        passes: &[PipelineStep],
        resolve_state: &dyn Fn(&BaseState) -> State,
    ) -> Self {
        let levels_by_owner = targets
            .iter()
            .map(|t| (t.name.clone(), t.level))
            .collect::<HashMap<_, _>>();
        let tmp = passes
            .iter()
            .map(|p| match p {
                PipelineStep::Render(p) => {
                    let mut outputs: Vec<_> = p
                        .outputs
                        .iter()
                        .map(|e| e.get())
                        .map(|i| Image::of_attachment(&i))
                        .collect();
                    let mut inputs = Vec::with_capacity(p.inputs.len());
                    for input in p.inputs.iter().map(|i| i.get()) {
                        for lvl in
                            Self::level_range_for(&input.name, input.level.get(), &levels_by_owner)
                        {
                            inputs.push(Image {
                                level: lvl,
                                name: input.name().to_string(),
                            });
                        }
                    }
                    if let Some(d) = &p.depth_stencil {
                        if p.outputs.iter().any(|o| o.get().name == *d) {
                            panic!(
                                "pass '{}' lists its depth/stencil attachment '{}' in its outputs! \
                                an image cannot be a target \
                                and a depth/stencil attachment at the same time!",
                                p.name, d
                            );
                        }
                        let state = resolve_state(&p.state);
                        let writing = Pipeline::handle_option(state.writing);
                        let clearing = Pipeline::handle_option(state.clearing);
                        let stencil = Pipeline::handle_option(state.stencil);
                        let image = Image {
                            name: d.clone(),
                            level: 0,
                        };
                        if Self::is_mutating_depth_stencil(&writing, &clearing, &stencil) {
                            outputs.push(image);
                        } else if !inputs
                            .iter()
                            .any(|e| e.name == image.name && e.level == image.level)
                        {
                            inputs.push(image);
                        }
                    }
                    let aliased = outputs.iter().find(|o| {
                        inputs
                            .iter()
                            .any(|i| i.name == o.name && i.level == o.level)
                    });
                    if let Some(alias) = aliased {
                        panic!(
                            "pass '{}' both targets and samples attachment '{}' (mip {}), this is unsupported!",
                            p.name, alias.name, alias.level
                        );
                    }
                    Pass {
                        name: p.name.clone(),
                        is_blitting: false,
                        inputs,
                        outputs,
                    }
                }
                // Blit pass has only one input/output, re-represent as single item vecs
                PipelineStep::Blit(p) => {
                    let input = Image::of_attachment(&p.input.get());
                    let output = Image::of_attachment(&p.output.get());
                    // Same aliasing rule as for render passes: a blit cannot read and write one
                    // subresource, no barrier makes that valid.
                    if input == output {
                        panic!(
                            "pass '{}' both targets and samples attachment '{}' (mip {}), this is unsupported!",
                            p.name, output.name, output.level
                        );
                    }
                    Pass {
                        name: p.name.clone(),
                        is_blitting: true,
                        inputs: [input].into(),
                        outputs: [output].into(),
                    }
                }
                _ => panic!("unsupported pipeline step!"),
            })
            .collect();
        BarrierGen {
            passes: tmp,
            levels_by_owner,
        }
    }

    fn level_range_for(
        name: &str,
        level_usage: u8,
        levels_by_owner: &HashMap<String, u8>,
    ) -> Range<u8> {
        let owner_levels = match levels_by_owner.get(name) {
            Some(r) => *r,
            None => panic!("levels for attachment '{}' not found!", name),
        };
        if MipMap::is_all_levels_value(level_usage) {
            0..owner_levels
        } else {
            level_usage..level_usage + 1
        }
    }

    /// Whether a pass with this state writes the depth/stencil attachment it declares.
    pub fn is_mutating_depth_stencil(
        writing: &WriteDesc,
        clearing: &ClearDesc,
        stencil: &StencilDesc,
    ) -> bool {
        // A clear/stencil op is considered a write even with depth writes disabled; an enabled
        // stencil state counts even if every op is KEEP, so this errs towards "written".
        writing.depth_or_stencil()
            || clearing.depth.is_some()
            || clearing.stencil.is_some()
            || !stencil.disabled
    }

    fn stage_access_for(
        layout: vk::ImageLayout,
        depth_or_stencil: bool,
    ) -> (vk::PipelineStageFlags2, vk::AccessFlags2) {
        use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
        match (layout, depth_or_stencil) {
            (L::TRANSFER_SRC_OPTIMAL, _) => (S::TRANSFER, A::TRANSFER_READ),
            (L::TRANSFER_DST_OPTIMAL, _) => (S::TRANSFER, A::TRANSFER_WRITE),
            /*
             * A previous pass rendered into it. Read|write because a depth attachment may be used
             * only for testing (ATTACHMENT_OPTIMAL without ever being written), so the layout alone
             * cannot distinguish "wrote depth" from "depth-tested it".
             */
            (L::ATTACHMENT_OPTIMAL, true) => (
                S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS,
                A::DEPTH_STENCIL_ATTACHMENT_READ | A::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
            (L::ATTACHMENT_OPTIMAL, false) => {
                (S::COLOR_ATTACHMENT_OUTPUT, A::COLOR_ATTACHMENT_WRITE)
            }
            // A previous pass sampled it (and may have depth-tested it too).
            (L::READ_ONLY_OPTIMAL, true) => (
                S::FRAGMENT_SHADER | S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS,
                A::SHADER_SAMPLED_READ | A::DEPTH_STENCIL_ATTACHMENT_READ,
            ),
            (L::READ_ONLY_OPTIMAL, false) => (S::FRAGMENT_SHADER, A::SHADER_SAMPLED_READ),
            // Nothing to wait on: the previous contents are discarded.
            (L::UNDEFINED, _) => (S::ALL_COMMANDS, A::NONE),
            (layout, depth_or_stencil) => panic!(
                "no stage/access mapping for image layout {:?} (depth_or_stencil: {})",
                layout, depth_or_stencil
            ),
        }
    }

    /// First layout every attachment/mip must be in when the pipeline starts, in pass order.
    pub fn first_layouts(&self) -> HashMap<(String, u8), vk::ImageLayout> {
        let mut layouts: HashMap<(String, u8), vk::ImageLayout> = HashMap::new();
        for pass in &self.passes {
            for image in &pass.inputs {
                if !image.is_default() {
                    layouts
                        .entry((image.name.clone(), image.level))
                        .or_insert(Role::Read.layout(pass.is_blitting));
                }
            }
            for image in &pass.outputs {
                if !image.is_default() {
                    layouts
                        .entry((image.name.clone(), image.level))
                        .or_insert(Role::Write.layout(pass.is_blitting));
                }
            }
        }
        layouts.shrink_to_fit();
        layouts
    }

    /// Decide what the barrier for `(name, level)` has to do, given the role the current pass
    /// needs and the role the previous pass left behind.
    fn eval_barrier_for(
        prev_pass: &Pass,
        name: &str,
        level: u8,
        role: Role,
        new_layout: vk::ImageLayout,
    ) -> BarrierEval {
        match prev_pass.role_of(name, level) {
            None => BarrierEval::next_pass(),
            Some((prev_role, prev_layout)) => {
                // Same-layout write->write and read->write still need the masks, so only a
                // read->read in one layout may be skipped.
                if prev_role.is_write() || role.is_write() || prev_layout != new_layout {
                    BarrierEval::of(prev_layout, new_layout)
                } else {
                    BarrierEval::already_issued()
                }
            }
        }
    }

    pub fn gen_image_barriers_for<'a>(
        &self,
        currenti: usize,
        inputs: &[Attachment],
        outputs: &[Attachment],
    ) -> Vec<vk::ImageMemoryBarrier2<'a>> {
        /// One `(image, mip, role)` the current pass touches.
        struct Use<'a> {
            attachment: &'a Attachment,
            level: u8,
            role: Role,
        }
        let curr = &self.passes[currenti];
        let curr_is_blitting = curr.is_blitting;
        fn wrap_around(index: usize, length: usize) -> usize {
            if index == 0 { length - 1 } else { index - 1 }
        }
        let mut uses: Vec<Use> = Vec::new();
        for input in inputs {
            if input.is_default() {
                panic!("Can't read from the default attachment!")
            }
            let level_range =
                Self::level_range_for(&input.name, input.level_usage, &self.levels_by_owner);
            // We may need to emit one barrier per mip map level if the input reads several of them
            for level in level_range {
                uses.push(Use {
                    attachment: input,
                    level,
                    role: Role::Read,
                });
            }
        }
        for output in outputs {
            if output.is_default() {
                /*
                 * Handled in the rendering loop, since the swapchain
                 * changes which image this barrier refers to.
                 */
                continue;
            }
            uses.push(Use {
                attachment: output,
                level: output.level_usage, // always a specific mip
                role: Role::Write,
            });
        }

        let mut barriers: Vec<(&str, bool, vk::ImageMemoryBarrier2)> = Vec::new();
        for usage in uses {
            let attachment = usage.attachment;
            let depth_or_stencil = attachment.format.has_depth_or_stencil();
            let new_layout = usage.role.layout(curr_is_blitting);
            let (dst_stage, dst_access) = Self::stage_access_for(new_layout, depth_or_stencil);
            // Search back starting from the current pass
            let mut i = currenti;
            let mut found = false;
            loop {
                i = wrap_around(i, self.passes.len());
                if i == currenti {
                    // Looped back to the current pass, nothing to check
                    break;
                }
                let prev = &self.passes[i];
                let ev_barrier = Self::eval_barrier_for(
                    prev,
                    &attachment.name,
                    usage.level,
                    usage.role,
                    new_layout,
                );
                if ev_barrier.already_issued {
                    found = true;
                    break;
                }
                if ev_barrier.keep_searching {
                    continue;
                }
                /*
                 * The old layout is the role the previous pass played; both stage and access
                 * masks come from it, not from the current pass's format.
                 */
                let (src_stage, src_access) =
                    Self::stage_access_for(ev_barrier.old_layout, depth_or_stencil);
                let barrier = vk::ImageMemoryBarrier2::default()
                    .image(attachment.image)
                    .src_access_mask(src_access)
                    .dst_access_mask(dst_access)
                    .old_layout(ev_barrier.old_layout)
                    .new_layout(ev_barrier.new_layout)
                    .src_stage_mask(src_stage)
                    .dst_stage_mask(dst_stage)
                    .subresource_range(Attachment::subresource_range_wlevels(
                        attachment.format.aspect(),
                        usage.level as u32,
                        1,
                    ));
                barriers.push((&attachment.name, usage.role.is_write(), barrier));
                found = true;
                break;
            }
            if !found && !usage.role.is_write() {
                /*
                 * Nothing in the ring produces this image, so there is no transition to emit —
                 * the one-time seed in `Pipeline::gen_initial_barriers` is all it gets. Reading
                 * an attachment no pass writes means the pass graph is unfinished.
                 */
                log::warn!(
                    "pass '{}' reads attachment '{}' mip {} but no pass writes it; relying on the initial layout",
                    curr.name,
                    attachment.name,
                    usage.level,
                );
            }
        }
        if log::log_enabled!(log::Level::Trace) {
            // Log the generated barriers if we're in TRACE logging level
            log::trace!(
                "emitted {} barriers for pass {} at index {}",
                barriers.len(),
                self.passes[currenti].name,
                currenti,
            );
            barriers.iter().enumerate().for_each(|e| {
                let tmp = format!("{:?}", e.1.2)
                    .replace("{", "{\n")
                    .replace(", ", ",\n ")
                    .replace("}", "\n}");
                log::trace!(
                    "pass {} at {}, barrier {}, {}: {} \n{}",
                    self.passes[currenti].name,
                    currenti,
                    e.0,
                    if e.1.1 { "output" } else { "input" },
                    e.1.0,
                    tmp,
                );
            });
        }
        barriers.iter().map(|e| e.2).collect()
    }
}
