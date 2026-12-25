import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { commands } from "@/bindings";

/**
 * After "Apagar todos os dados" restarts the app, says how it ended. Waits
 * for the first screen: a notice sent before it would never be seen, and the
 * core gives the outcome only once.
 */
export function useErasureOutcome(isScreenReady: boolean): void {
  const { t } = useTranslation();
  useEffect(() => {
    if (!isScreenReady) return;
    void commands
      .dataEraseTakeOutcome()
      .then((result) => {
        if (result.status === "error" || result.data === null) return;
        if (result.data === "done") {
          toast.success(t("settings.privacy.erase.done"));
          return;
        }
        toast.error(
          t(
            result.data === "keys_left"
              ? "settings.privacy.erase.keysLeft"
              : "settings.privacy.erase.incomplete",
          ),
          { duration: Infinity },
        );
      })
      .catch((error) => console.warn("No erasure outcome:", error));
  }, [isScreenReady, t]);
}
