export type StepStatus = "done" | "current" | "todo";

export type SetupState = {
  /** pc_check found no iTunes / driver problem. */
  itunesOk: boolean;
  /** At least one iPhone is listed. */
  devicePresent: boolean;
  /** An iPhone is selected (so it is paired). */
  deviceSelected: boolean;
  signedIn: boolean;
  hasInstalls: boolean;
  trustDone: boolean;
  /** true / false when known, null when unknown or no phone. */
  devMode: boolean | null;
  devModeDone: boolean;
  refreshUnderstood: boolean;
  /** Everything was finished once: stays finished when the phone is unplugged. */
  complete: boolean;
};

export const SETUP_STEP_COUNT = 8;

export const EMPTY_SETUP_STATE: SetupState = {
  itunesOk: false,
  devicePresent: false,
  deviceSelected: false,
  signedIn: false,
  hasInstalls: false,
  trustDone: false,
  devMode: null,
  devModeDone: false,
  refreshUnderstood: false,
  complete: false,
};

/** Which of the 8 setup steps are done; the first one that is not is "current". */
export function setupProgress(state: SetupState): {
  steps: StepStatus[];
  done: number;
} {
  if (state.complete) {
    return {
      steps: Array<StepStatus>(SETUP_STEP_COUNT).fill("done"),
      done: SETUP_STEP_COUNT,
    };
  }
  const flags = [
    state.itunesOk,
    state.devicePresent || state.deviceSelected,
    state.deviceSelected,
    state.signedIn,
    state.hasInstalls,
    state.trustDone,
    state.devMode === true || (state.devMode === null && state.devModeDone),
    state.refreshUnderstood,
  ];
  let currentTaken = false;
  const steps: StepStatus[] = flags.map((ok) => {
    if (ok) return "done";
    if (!currentTaken) {
      currentTaken = true;
      return "current";
    }
    return "todo";
  });
  return { steps, done: flags.filter(Boolean).length };
}
