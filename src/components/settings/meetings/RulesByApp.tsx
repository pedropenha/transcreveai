import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import { toast } from "sonner";
import {
  commands,
  type CommandError,
  type MeetingAppRule,
  type Result,
} from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { SettingContainer } from "../../ui/SettingContainer";
import { SettingsGroup } from "../../ui/SettingsGroup";
import {
  RULE_ACTIONS,
  programFile,
  ruleRows,
  sameRule,
  titlePattern,
  type RuleAction,
  type RuleRow,
} from "./meetingRules";

/** What went wrong with a rule, as a key under `settings.meetingSettings.rules`. */
class RuleError extends Error {}

async function dataOf<T>(
  call: Promise<Result<T, CommandError>>,
  errorKey: (error: CommandError) => string,
): Promise<T> {
  const result = await call;
  if (result.status === "ok") return result.data;
  console.warn("Meeting rule refused:", result.error);
  throw new RuleError(errorKey(result.error));
}

/** Rules by app (FR-008-15): ask, start by itself or never ask. */
export const RulesByApp: React.FC<{
  /** "Gravar sem perguntar" is on for every meeting. */
  startsByItself: boolean;
}> = ({ startsByItself }) => {
  const { t } = useTranslation();
  const [rules, setRules] = useState<MeetingAppRule[] | null>(null);
  const [hasError, setHasError] = useState(false);
  const [isBusy, setIsBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      setRules(await dataOf(commands.meetingRulesList(), () => "loadError"));
      setHasError(false);
    } catch (error) {
      console.warn("Loading the meeting rules failed:", error);
      setHasError(true);
    }
  }, []);
  useEffect(() => {
    void load();
    // The notice of a meeting changes rules too ("nunca perguntar").
    const reload = () => void load();
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [load]);

  /** Run a change and read the rules again; false when it did not work. */
  const change = async (action: () => Promise<void>): Promise<boolean> => {
    setIsBusy(true);
    try {
      await action();
      return true;
    } catch (error) {
      const key = error instanceof RuleError ? error.message : "saveError";
      toast.error(t(`settings.meetingSettings.rules.${key}`));
      return false;
    } finally {
      // Also after a failure: part of an app's rules may have changed.
      await load();
      setIsBusy(false);
    }
  };

  const setAction = (row: RuleRow, action: string) =>
    change(async () => {
      for (const id of row.ids) {
        await dataOf(
          commands.meetingRuleSetAction(id, action),
          () => "saveError",
        );
      }
    });

  const remove = (row: RuleRow) =>
    change(async () => {
      for (const id of row.ids) {
        await dataOf(commands.meetingRuleDelete(id), () => "saveError");
      }
    });

  const add = async (rule: NewRule) => {
    const existing = sameRule(rules ?? [], rule.program, rule.windowTitle);
    if (existing !== undefined) {
      toast.error(
        t("settings.meetingSettings.rules.alreadyThere", {
          app: existing.label,
        }),
      );
      return false;
    }
    return change(async () => {
      await dataOf(
        commands.meetingRuleAdd(
          rule.program,
          rule.name,
          titlePattern(rule.windowTitle),
          rule.action,
        ),
        // The form checks the rest: what is left to refuse is a browser
        // without a window title, which would match every tab.
        (error) =>
          error.code === "invalid_input" ? "browserNeedsTitle" : "saveError",
      );
    });
  };

  return (
    <>
      <SettingsGroup
        title={t("settings.meetingSettings.rules.title")}
        description={t("settings.meetingSettings.rules.description")}
      >
        {startsByItself ? (
          <p className="px-4 py-3 text-sm">
            {t("settings.meetingSettings.rules.askAlsoRecords")}
          </p>
        ) : null}
        {hasError ? (
          <div
            className="flex items-center justify-between px-4 py-3"
            role="alert"
          >
            <p className="text-sm">
              {t("settings.meetingSettings.rules.loadError")}
            </p>
            <Button variant="secondary" size="sm" onClick={() => void load()}>
              {t("notes.retry")}
            </Button>
          </div>
        ) : (
          ruleRows(rules ?? []).map((row) => (
            <RuleItem
              key={row.key}
              row={row}
              isBusy={isBusy}
              onAction={(action) => void setAction(row, action)}
              onRemove={() => void remove(row)}
            />
          ))
        )}
      </SettingsGroup>
      <NewRuleForm isBusy={isBusy} onAdd={add} />
    </>
  );
};

const useActionOptions = () => {
  const { t } = useTranslation();
  return RULE_ACTIONS.map((value) => ({
    value,
    label: t(`settings.meetingSettings.rules.actions.${value}`),
  }));
};

const RuleItem: React.FC<{
  row: RuleRow;
  isBusy: boolean;
  onAction: (action: string) => void;
  onRemove: () => void;
}> = ({ row, isBusy, onAction, onRemove }) => {
  const { t } = useTranslation();
  const options = useActionOptions();
  const detail = [
    row.program,
    row.windowTitle === null
      ? null
      : t("settings.meetingSettings.rules.titleHas", { text: row.windowTitle }),
  ]
    .filter(Boolean)
    .join(" · ");
  const removeLabel = t("settings.meetingSettings.rules.remove", {
    app: row.label,
  });
  return (
    <div role="group" aria-label={row.label}>
      <SettingContainer
        title={row.label}
        description={detail}
        descriptionMode="inline"
        grouped
      >
        <div className="flex items-center gap-2">
          {row.isRemovable ? (
            <button
              type="button"
              className="icon-button"
              aria-label={removeLabel}
              title={removeLabel}
              disabled={isBusy}
              onClick={onRemove}
            >
              <Trash2 width={16} height={16} aria-hidden="true" />
            </button>
          ) : null}
          <Dropdown
            label={t("settings.meetingSettings.rules.actionOf", {
              app: row.label,
            })}
            options={options}
            selectedValue={row.action}
            placeholder={t("settings.meetingSettings.rules.mixed")}
            onSelect={onAction}
            disabled={isBusy}
          />
        </div>
      </SettingContainer>
    </div>
  );
};

interface NewRule {
  name: string;
  program: string;
  windowTitle: string;
  action: RuleAction;
}

const EMPTY_RULE: NewRule = {
  name: "",
  program: "",
  windowTitle: "",
  action: "ask",
};

const NewRuleForm: React.FC<{
  isBusy: boolean;
  onAdd: (rule: NewRule) => Promise<boolean>;
}> = ({ isBusy, onAdd }) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const options = useActionOptions();
  const [rule, setRule] = useState(EMPTY_RULE);
  const program = programFile(rule.program, osType);
  const canAdd = program !== "" && !isBusy;
  const programHint =
    program === ""
      ? t(
          osType === "windows"
            ? "settings.meetingSettings.rules.form.programHintWindows"
            : "settings.meetingSettings.rules.form.programHint",
        )
      : t("settings.meetingSettings.rules.form.programFound", {
          file: program,
        });

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!canAdd) return;
    const name = rule.name.trim() || program.replace(/\.(exe|app)$/i, "");
    if (await onAdd({ ...rule, name, program })) setRule(EMPTY_RULE);
  };

  const field = (
    key: "program" | "name" | "windowTitle",
    placeholder: string,
    hint?: string,
  ) => (
    <label className="block text-sm font-medium">
      <span className="mb-1 block">
        {t(`settings.meetingSettings.rules.form.${key}`)}
      </span>
      <Input
        className="w-full"
        value={rule[key]}
        placeholder={placeholder}
        onChange={(event) =>
          setRule((current) => ({ ...current, [key]: event.target.value }))
        }
      />
      {hint === undefined ? null : (
        <span className="mt-1 block text-xs font-normal text-text/70">
          {hint}
        </span>
      )}
    </label>
  );

  return (
    <SettingsGroup title={t("settings.meetingSettings.rules.form.heading")}>
      <form
        className="grid gap-3 px-4 py-3 sm:grid-cols-2"
        aria-label={t("settings.meetingSettings.rules.form.heading")}
        onSubmit={(event) => void submit(event)}
      >
        {field("program", "Discord", programHint)}
        {field(
          "name",
          t("settings.meetingSettings.rules.form.namePlaceholder"),
        )}
        {field(
          "windowTitle",
          t("settings.meetingSettings.rules.form.windowTitlePlaceholder"),
        )}
        <div className="text-sm font-medium">
          <span className="mb-1 block">
            {t("settings.meetingSettings.rules.form.action")}
          </span>
          <Dropdown
            label={t("settings.meetingSettings.rules.form.action")}
            options={options}
            selectedValue={rule.action}
            onSelect={(action) =>
              setRule((current) => ({
                ...current,
                action: action as RuleAction,
              }))
            }
          />
        </div>
        <div className="sm:col-span-2">
          <Button type="submit" variant="secondary" disabled={!canAdd}>
            {t("settings.meetingSettings.rules.form.add")}
          </Button>
        </div>
      </form>
    </SettingsGroup>
  );
};
