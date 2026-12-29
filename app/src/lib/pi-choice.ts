// The Pi provider and model pickers (0.7 item 2, owner 2026-11-30). One
// source for both places that show them: the "Pi — experimental" section
// and, with Pi chosen, the fields under "classification agent". Both read
// the same list (read once from Pi itself, never from Pi's files), the same
// settings value, and build their options here; a change in one place is
// the same change in the other. Nothing here saves or sends anything.
import type {CoreError, PiModelList, PiProvider, PiSettings} from "../bridge";

/** The model option that passes Pi's own default for the provider. */
export const PI_DEFAULT = "__pi_default__";
/** The placeholder shown while no provider is chosen. */
export const PI_NONE = "__none__";

export type PiListState =
  | {state: "idle" | "loading"}
  | {state: "ok"; list: PiModelList}
  | {state: "error"; error: CoreError};

/** The labels the options need, in the screen's language. */
export type PiChoiceWords = {
  choose: string;
  notListed: string;
  piDefault: (model: string) => string;
};

export type PiOption = {value: string; label: string; disabled?: boolean};

export type PiChoiceFields =
  | {mode: "loading"}
  | {mode: "manual"}
  | {
      mode: "list";
      providerValue: string;
      providerOptions: PiOption[];
      /** The listed provider chosen, if any: the model list shows only then. */
      provider?: PiProvider;
      modelValue: string;
      modelOptions: PiOption[];
      /** A model is still required because this provider has no default. */
      noDefault: boolean;
      /** The unselected default is not in Pi's list. */
      defaultMissing?: string;
    };

/** With Pi as the classification agent the Pi pickers replace the Claude
 * fields under "classification agent"; every other agent keeps Claude's. */
export function piFieldsShown(agent: string): boolean {
  return agent === "pi";
}

export function piProviders(list: PiListState): PiProvider[] {
  return list.state === "ok" ? list.list.providers : [];
}

/** What the pickers show for this list and this value. */
export function piChoiceFields(list: PiListState, value: PiSettings, words: PiChoiceWords): PiChoiceFields {
  if (list.state === "loading") return {mode: "loading"};
  const providers = piProviders(list);
  if (!providers.length) return {mode: "manual"};
  const provider = providers.find(p => p.id === value.provider);
  const providerOptions: PiOption[] = [
    ...(value.provider ? [] : [{value: PI_NONE, label: words.choose, disabled: true}]),
    ...providers.map(p => ({value: p.id, label: p.id})),
    ...(value.provider && !provider ? [{value: value.provider, label: `${value.provider} (${words.notListed})`}] : []),
  ];
  const modelOptions: PiOption[] = provider
    ? [
        ...(provider.default_model
          ? [{value: PI_DEFAULT, label: words.piDefault(provider.default_model), disabled: !provider.default_listed}]
          : []),
        ...provider.models.map(m => ({value: m.id, label: m.id})),
        ...(value.model && !provider.models.some(m => m.id === value.model)
          ? [{value: value.model, label: `${value.model} (${words.notListed})`}]
          : []),
      ]
    : [];
  return {
    mode: "list",
    providerValue: value.provider || PI_NONE,
    providerOptions,
    provider,
    modelValue: value.model || PI_DEFAULT,
    modelOptions,
    noDefault: !value.model && !!provider && !provider.default_model,
    defaultMissing: !value.model && provider?.default_model && !provider.default_listed ? provider.default_model : undefined,
  };
}

/** Choosing a listed provider: its default model when Pi lists it, else its
 * first model. An id that is not listed changes nothing. */
export function choosePiProvider(list: PiListState, id: string): Pick<PiSettings, "provider" | "model"> | null {
  const next = piProviders(list).find(p => p.id === id);
  if (!next) return null;
  return {provider: id, model: next.default_model && next.default_listed ? "" : next.models[0]?.id ?? ""};
}

/** Choosing a model: "Pi default" is stored as an empty model. */
export function choosePiModel(choice: string): Pick<PiSettings, "model"> {
  return {model: choice === PI_DEFAULT ? "" : choice};
}

/** Every picker change goes through here: only the named fields change, so
 * enabled, thinking and account stay as they are. */
export function patchPi(value: PiSettings, patch: Partial<Pick<PiSettings, "provider" | "model">> | null): PiSettings {
  return patch ? {...value, ...patch} : value;
}
