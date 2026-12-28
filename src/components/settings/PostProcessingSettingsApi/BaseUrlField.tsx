import React, { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "../../ui/Input";
import { isAllowedBaseUrl } from "./baseUrl";

interface BaseUrlFieldProps {
  value: string;
  onBlur: (value: string) => void;
  disabled: boolean;
  placeholder?: string;
  className?: string;
}

export const BaseUrlField: React.FC<BaseUrlFieldProps> = React.memo(
  ({ value, onBlur, disabled, placeholder, className = "" }) => {
    const { t } = useTranslation();
    const errorId = useId();
    const [localValue, setLocalValue] = useState(value);
    const [isRefused, setIsRefused] = useState(false);

    // Sync with prop changes
    React.useEffect(() => {
      setLocalValue(value);
      setIsRefused(false);
    }, [value]);

    const handleBlur = () => {
      // An empty field is left alone by the caller, which keeps the saved value.
      const refused = localValue.trim() !== "" && !isAllowedBaseUrl(localValue);
      setIsRefused(refused);
      if (!refused) onBlur(localValue);
    };

    const disabledMessage = disabled
      ? "Base URL is managed by the selected provider."
      : undefined;

    return (
      <div className={`flex-1 min-w-[360px] ${className}`}>
        <Input
          type="text"
          value={localValue}
          onChange={(event) => setLocalValue(event.target.value)}
          onBlur={handleBlur}
          placeholder={placeholder}
          variant="compact"
          disabled={disabled}
          className="w-full"
          title={disabledMessage}
          aria-invalid={isRefused}
          aria-describedby={isRefused ? errorId : undefined}
        />
        {isRefused && (
          <p
            id={errorId}
            role="alert"
            className="mt-1 text-xs"
            style={{ color: "var(--state-error)" }}
          >
            {t("settings.postProcessing.api.baseUrl.insecure")}
          </p>
        )}
      </div>
    );
  },
);

BaseUrlField.displayName = "BaseUrlField";
