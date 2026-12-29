import type { FormErrors } from "@mantine/form";
import {
  useCallback,
  useRef,
  useState,
  type ReactNode,
  type SyntheticEvent,
} from "react";
import { errorText } from "@app/lib/error-text";

type Submission = () => Promise<unknown> | void;

/** Runs one submission at a time and says why one failed; resolves whether it
 * succeeded. */
function useGuard(
  setBusy: (busy: boolean) => void,
  setError: (error: string) => void,
) {
  const locked = useRef(false);
  return useCallback(
    async (submission: Submission) => {
      // State updates render later, so the ref also blocks a second click in this frame.
      if (locked.current) return false;
      locked.current = true;
      setBusy(true);
      setError("");
      try {
        await submission();
        return true;
      } catch (cause) {
        // Same wording as the toast the rest of the app shows for a failed save.
        setError(errorText(cause));
        return false;
      } finally {
        locked.current = false;
        setBusy(false);
      }
    },
    [setBusy, setError],
  );
}

/** What `useForm` (@mantine/form) leaves to its caller: `form.onSubmit` runs
 * a second press too, and drops what a handler throws. Here a failure becomes
 * the form's `root` error, and `form.submitting` also covers what runs outside
 * `onSubmit`, such as Delete. */
export function useFormGuard({
  setSubmitting,
  setFieldError,
}: {
  setSubmitting: (submitting: boolean) => void;
  setFieldError: (path: string, error: ReactNode) => void;
}) {
  return useGuard(
    setSubmitting,
    useCallback((error) => setFieldError("root", error), [setFieldError]),
  );
}

/** Focuses a field by its form path; false where the form shows no such one.
 * Not `form.getInputNode`: it searches the document, where a page kept alive
 * may hold a field of the same path. */
export const focusField = (form: Element | undefined, path: string) => {
  const field = form?.querySelector<HTMLElement>(`[data-path="${path}"]`);
  field?.focus();
  return Boolean(field);
};

/** For `form.onSubmit`: what fails the form's own check is corrected from its
 * first field. The errors come in the order of the `validate` rules. */
export const focusFirstError = (
  errors: FormErrors,
  _values: unknown,
  event?: SyntheticEvent<HTMLFormElement>,
) => {
  const form = event?.currentTarget;
  Object.keys(errors).some((path) => focusField(form, path));
};

/** The same for an action that is not a form's. */
export function useSubmissionGuard() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  return { busy, error, run: useGuard(setBusy, setError) };
}
