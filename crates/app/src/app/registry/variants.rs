//! The content variants of a bar, loaded when the first output that runs one appears and
//! forgotten when its last output leaves.
use std::collections::{HashMap, HashSet};

use cranky_module_runtime::ports::{ModuleSetup, RegistryLoadError};
use cranky_primitives::{BarName, ContentVariant, ModuleId};

use super::{BarScope, LoadedModule, ModuleRegistry, WatchLayoutSender};

impl ModuleRegistry {
    /// Loads the variant `variant` of a bar, then spawns an actor for each of its modules and
    /// keeps its task. When a module fails, nothing of the variant stays loaded.
    pub(super) fn load_and_spawn_variant<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &mut self,
        variant: &(BarName, ContentVariant),
        setup: &ModuleSetup<'_, Fact, LS, DS, US>,
    ) -> Result<HashMap<ModuleId, WatchLayoutSender>, RegistryLoadError> {
        let (name, content) = variant;
        let bar = setup
            .config()
            .bars()
            .get(name)
            .ok_or_else(|| {
                RegistryLoadError::ModuleNotFound(cranky_primitives::ModuleName::new(name.as_str()))
            })?
            .in_variant(content);
        let scope = BarScope::new(setup.config(), &bar).in_variant(content.clone());
        let first = self.next_module_id;
        if let Err(error) = self.load_bar(&scope) {
            self.forget_since(first);
            return Err(error);
        }
        Ok(self.spawn_loaded_since(first, setup.deps()))
    }

    /// Spawns the actors of the modules loaded from the id `first` on, keeping their tasks.
    fn spawn_loaded_since<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &mut self,
        first: u32,
        deps: &cranky_module_runtime::ports::ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> HashMap<ModuleId, WatchLayoutSender> {
        let loaded: Vec<LoadedModule> = self
            .modules
            .extract_if(|id, _| id.value() >= first)
            .map(|(id, module)| LoadedModule { id, module })
            .collect();
        loaded
            .into_iter()
            .map(|module| self.spawn_kept(module, deps))
            .collect()
    }

    /// Spawns the actor of `loaded`, keeping its task, and returns its id and layout sender.
    fn spawn_kept<
        Fact: cranky_canvas::ports::canvas::CanvasFactory + 'static,
        LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
        DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
        US: cranky_render::vdom::domain::UiCommandSender + 'static,
    >(
        &mut self,
        loaded: LoadedModule,
        deps: &cranky_module_runtime::ports::ModuleRuntimeDependencies<Fact, LS, DS, US>,
    ) -> (ModuleId, WatchLayoutSender) {
        let id = loaded.id;
        let (sender, handle) = self.spawn_site_actor(loaded, deps);
        self.actor_handles.insert(id, handle);
        (id, sender)
    }

    /// Forgets the modules of the variant `variant`, the root, the placed modules and everything
    /// embedded below them, and stops their actors. Returns their ids.
    pub(super) fn forget_variant(&mut self, variant: &(BarName, ContentVariant)) -> Vec<ModuleId> {
        let mut doomed: HashSet<ModuleId> = self
            .sites
            .iter()
            .filter(|(_, site)| site.key.bar() == &variant.0 && site.key.variant() == &variant.1)
            .map(|(id, _)| *id)
            .collect();
        while let Some(child) = self
            .sites
            .iter()
            .find(|(id, site)| {
                !doomed.contains(id) && site.parent.is_some_and(|parent| doomed.contains(&parent))
            })
            .map(|(id, _)| *id)
        {
            doomed.insert(child);
        }
        let mut ids: Vec<ModuleId> = doomed.into_iter().collect();
        ids.sort_by_key(|id| id.value());
        self.forget(&ids);
        ids
    }

    /// Forgets every module loaded from the id `first` on: what a failed variant load leaves.
    fn forget_since(&mut self, first: u32) {
        let mut ids: Vec<ModuleId> = self
            .module_configs
            .keys()
            .copied()
            .filter(|id| id.value() >= first)
            .collect();
        ids.sort_by_key(|id| id.value());
        self.forget(&ids);
    }

    /// Removes `ids` from every map of the registry and stops their actors, then recomputes the
    /// signals the remaining modules subscribe to.
    fn forget(&mut self, ids: &[ModuleId]) {
        for id in ids {
            self.modules.remove(id);
            self.module_configs.remove(id);
            self.sites.remove(id);
            self.signal_subscriptions.remove(id);
            self.library_records.remove(id);
        }
        ids.iter()
            .filter_map(|id| self.actor_handles.remove(id))
            .for_each(|handle| handle.abort());
        let gone: HashSet<ModuleId> = ids.iter().copied().collect();
        self.module_ids.retain(|id| !gone.contains(id));
        self.site_index.retain(|_, id| !gone.contains(id));
        self.root_modules.retain(|_, id| !gone.contains(id));
        self.name_to_ids.retain(|_, listed| {
            listed.retain(|id| !gone.contains(id));
            !listed.is_empty()
        });
        self.recompute_active_signals();
    }
}
