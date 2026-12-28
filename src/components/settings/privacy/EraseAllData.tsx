import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Input } from "../../ui/Input";
import { SettingContainer } from "../../ui/SettingContainer";
import { SettingsGroup } from "../../ui/SettingsGroup";

/** Keys under `settings.privacy.erase.errors`. */
type EraseError = "busy" | "other";

/**
 * The core erases the keys, closes the app and erases the files at the next
 * start (FR-011-13). An error means that nothing was erased.
 */
async function eraseAndRestart(
  includeModels: boolean,
): Promise<EraseError | null> {
  try {
    const result = await commands.dataEraseRequest(includeModels);
    if (result.status === "error") {
      return result.error.code === "busy" ? "busy" : "other";
    }
  } catch (error) {
    console.warn("Erasing the data failed:", error);
    return "other";
  }
  localStorage.clear();
  return null;
}

/** "Apagar todos os dados", confirmed by typing a word. */
export const EraseAllData: React.FC = () => {
  const { t } = useTranslation();
  const [isOpen, setIsOpen] = useState(false);
  return (
    <SettingsGroup title={t("settings.privacy.erase.group")}>
      <SettingContainer
        title={t("settings.privacy.erase.title")}
        description={t("settings.privacy.erase.description")}
        descriptionMode="inline"
        grouped
      >
        <Button
          variant="danger-ghost"
          size="sm"
          onClick={() => setIsOpen(true)}
        >
          {t("settings.privacy.erase.open")}
        </Button>
      </SettingContainer>
      {/* Mounted only while open: it always starts empty. */}
      {isOpen ? <EraseDialog onClose={() => setIsOpen(false)} /> : null}
    </SettingsGroup>
  );
};

const EraseDialog: React.FC<{ onClose: () => void }> = ({ onClose }) => {
  const { t } = useTranslation();
  const [typed, setTyped] = useState("");
  const [includeModels, setIncludeModels] = useState(false);
  const [isErasing, setIsErasing] = useState(false);
  const [error, setError] = useState<EraseError | null>(null);
  const word = t("settings.privacy.erase.word");
  const isConfirmed = typed.trim().toLowerCase() === word.toLowerCase();
  const canErase = isConfirmed && !isErasing;

  const erase = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!canErase) return;
    setIsErasing(true);
    setError(null);
    const failure = await eraseAndRestart(includeModels);
    // Without one the app is closing: the dialog stays as it is until then.
    if (failure === null) return;
    setError(failure);
    setIsErasing(false);
  };

  return (
    <Dialog
      open
      title={t("settings.privacy.erase.title")}
      closeLabel={t("common.close")}
      dismissible={!isErasing}
      onOpenChange={onClose}
      footer={
        <>
          <Button variant="secondary" disabled={isErasing} onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button
            type="submit"
            form="erase-all-data"
            variant="danger"
            disabled={!canErase}
          >
            {t(
              isErasing
                ? "settings.privacy.erase.erasing"
                : "settings.privacy.erase.confirm",
            )}
          </Button>
        </>
      }
    >
      <form
        id="erase-all-data"
        className="space-y-4 text-sm"
        onSubmit={(event) => void erase(event)}
      >
        <p>{t("settings.privacy.erase.what")}</p>
        <p>{t("settings.privacy.erase.outside")}</p>
        <label className="flex items-start gap-2">
          <input
            type="checkbox"
            className="mt-0.5"
            checked={includeModels}
            disabled={isErasing}
            onChange={(event) => setIncludeModels(event.target.checked)}
          />
          <span>{t("settings.privacy.erase.includeModels")}</span>
        </label>
        <label className="block font-medium">
          <span className="mb-1 block">
            {t("settings.privacy.erase.typeWord", { word })}
          </span>
          <Input
            className="w-full"
            value={typed}
            disabled={isErasing}
            autoComplete="off"
            onChange={(event) => setTyped(event.target.value)}
          />
        </label>
        {error === null ? null : (
          <p className="st-note" data-tone="warning" role="alert">
            {t(`settings.privacy.erase.errors.${error}`)}
          </p>
        )}
      </form>
    </Dialog>
  );
};
