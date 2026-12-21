"use client";

import {
  useCallback,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { ApiClientError, configApi, getErrorDetails, getErrorMessage } from "@/lib/api";
import type { ConfigView, ErrorDetail, ServerConfigField } from "@/lib/types";
import {
  CONFIG_FIELD_META,
  CONFIG_INTEGER_RULES,
  CONFIG_READONLY_META,
  CONFIG_SECTIONS,
  LOG_LEVEL_OPTIONS,
  countDirtyFields,
  effectiveDisplay,
  isIntegerConfigField,
  isServerConfigField,
  readOnlyDisplay,
  toFormState,
  validateAndBuildConfigPatch,
  type ConfigFieldErrors,
  type ConfigFormState,
} from "./configModel";
import styles from "./config.module.css";

export interface ConfigEditorProps {
  /** 服务端配置视图（GET 或 PATCH 返回）；编辑器以其 `values` 为初值，父组件在保存/重载后以新 key 重新挂载。 */
  view: ConfigView;
  csrfToken: string | null;
  /** PATCH 成功回调（父组件更新视图、重新挂载编辑器、Toast 与保存提示）。 */
  onSaved(updated: ConfigView): void;
  /** 未保存修改状态变化（父组件用于「重新加载」前确认）。 */
  onDirtyChange(dirty: boolean): void;
  /** 点击「重新加载」（父组件负责脏检查确认与请求）。 */
  onReloadClick(): void;
  /** 父组件正在重新加载服务端配置。 */
  reloading: boolean;
}

function describeConfigSaveError(error: unknown): string {
  if (error instanceof ApiClientError) {
    const base = `保存配置失败：${error.message}（错误码：${error.code}）`;
    switch (error.code) {
      case "VALIDATION_FAILED":
        return `${base}。请检查标红的字段；所有修改均未生效（未写入 server.json）。`;
      case "PORT_CONFLICT":
        return `${base}。管理入口端口不能与任何实例的代理/隧道端口相同，请更换端口。`;
      case "CSRF_INVALID":
        return `${base}。会话校验失败，请刷新页面后重试。`;
      default:
        return `${base}。`;
    }
  }
  return `保存配置失败：${getErrorMessage(error, "请稍后重试")}`;
}

const fieldId = (field: ServerConfigField): string => `config-field-${field}`;
const hintId = (field: ServerConfigField): string => `config-field-${field}-hint`;
const ruleId = (field: ServerConfigField): string => `config-field-${field}-rule`;
const errorId = (field: ServerConfigField): string => `config-field-${field}-error`;

/**
 * 服务端配置表单编辑器（WP-FE-2）：
 * - 按四分区渲染全部 15 个可写字段（中文标签 + 说明/范围/单位/默认值 + 生效方式徽标 + 待重启徽标 + 当前生效值），
 *   并只读展示 dataDir / staticDir / metricsDbPath / version 四个只读项（无输入控件）。
 * - 保存时只提交相对 `view.values` 发生变化的字段（整数转 number、tls 路径空串转 null）。
 * - 前端校验必填/整数/范围/监听地址格式/tls 成对规则；服务端 422 details 映射到字段、409（如 adminPort 端口冲突）
 *   与网络/5xx 显示中文可读错误（含错误码与处置建议），失败时输入全部保留、后端值不变。
 * - 保存成功由父组件刷新视图并重新挂载（显示新的生效值/待重启徽标）；不在此组件内写任何持久化存储。
 */
export function ConfigEditor({
  view,
  csrfToken,
  onSaved,
  onDirtyChange,
  onReloadClick,
  reloading,
}: ConfigEditorProps): ReactNode {
  const [values, setValues] = useState<ConfigFormState>(() => toFormState(view.values));
  const [fieldErrors, setFieldErrors] = useState<ConfigFieldErrors>({});
  const [submitError, setSubmitError] = useState<{ title: string; message: string; details: ErrorDetail[] } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  const formRef = useRef<HTMLFormElement | null>(null);

  const initialForm = toFormState(view.values);
  const dirtyCount = countDirtyFields(values, view.values);
  const pendingRestartSet: ReadonlySet<string> = new Set<string>(view.pendingRestart);

  const updateField = useCallback(
    <K extends keyof ConfigFormState>(field: K, value: ConfigFormState[K]) => {
      const next = { ...values, [field]: value };
      setValues(next);
      setFieldErrors((previous) => {
        if (!(field in previous)) return previous;
        const nextErrors = { ...previous };
        delete nextErrors[field];
        return nextErrors;
      });
      setNotice(null);
      onDirtyChange(countDirtyFields(next, view.values) > 0);
    },
    [onDirtyChange, values, view.values],
  );

  const resetToInitial = () => {
    setValues(initialForm);
    setFieldErrors({});
    setSubmitError(null);
    setNotice(null);
    onDirtyChange(false);
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (savingRef.current) return;
    setNotice(null);
    setSubmitError(null);

    const { errors, patch, changedCount } = validateAndBuildConfigPatch(values, view.values);
    setFieldErrors(errors);
    if (Object.keys(errors).length > 0) {
      setSubmitError({
        title: "保存失败",
        message: "配置校验失败：请修正标红的字段后再保存（未向服务端发送请求，后端配置保持不变）。",
        details: [],
      });
      return;
    }
    if (changedCount === 0 || Object.keys(patch).length === 0) {
      setNotice("未检测到任何修改，无需保存。");
      return;
    }

    savingRef.current = true;
    setSaving(true);
    try {
      const updated = await configApi.update(patch, csrfToken);
      onSaved(updated);
    } catch (error) {
      // 服务端 422 details / 409 字段明细映射为字段错误；其余明细保留在顶部错误条。
      const details = getErrorDetails(error);
      const nextErrors: ConfigFieldErrors = {};
      const otherDetails: ErrorDetail[] = [];
      for (const detail of details) {
        if (isServerConfigField(detail.field)) {
          const previous = nextErrors[detail.field];
          nextErrors[detail.field] = previous ? `${previous}；${detail.message}` : detail.message;
        } else {
          otherDetails.push(detail);
        }
      }
      setFieldErrors(nextErrors);
      setSubmitError({ title: "保存失败", message: describeConfigSaveError(error), details: otherDetails });
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  };

  const renderField = (field: ServerConfigField): ReactNode => {
    const meta = CONFIG_FIELD_META[field];
    const id = fieldId(field);
    const error = fieldErrors[field];
    const isPending = pendingRestartSet.has(field);
    const isHot = view.applyMode[field] === "hot";
    const describedBy = [hintId(field), ruleId(field), error ? errorId(field) : null].filter(Boolean).join(" ");
    const invalid = error ? true : undefined;
    const disabled = saving;

    let control: ReactNode;
    if (meta.kind === "integer" && isIntegerConfigField(field)) {
      const rule = CONFIG_INTEGER_RULES[field];
      control = (
        <input
          id={id}
          name={field}
          type="number"
          inputMode="numeric"
          step={1}
          min={rule.min}
          max={rule.max}
          className={`input${error ? " is-invalid" : ""}`}
          value={values[field]}
          onChange={(event) => updateField(field, event.target.value)}
          disabled={disabled}
          aria-invalid={invalid}
          aria-describedby={describedBy}
        />
      );
    } else if (meta.kind === "boolean") {
      control = (
        <div className={styles.checkboxRow}>
          <input
            id={id}
            name={field}
            type="checkbox"
            className={`checkbox ${styles.checkbox}`}
            checked={values.metricsEnabled}
            onChange={(event) => updateField("metricsEnabled", event.target.checked)}
            disabled={disabled}
            aria-describedby={describedBy}
          />
          <span className={styles.checkboxState}>{values.metricsEnabled ? "已启用（true）" : "已关闭（false）"}</span>
        </div>
      );
    } else if (meta.kind === "enum") {
      control = (
        <select
          id={id}
          name={field}
          className={`select${error ? " is-invalid" : ""}`}
          value={values.logLevel}
          onChange={(event) => {
            const nextLevel = LOG_LEVEL_OPTIONS.find((option) => option.value === event.target.value)?.value ?? values.logLevel;
            updateField("logLevel", nextLevel);
          }}
          disabled={disabled}
          aria-invalid={invalid}
          aria-describedby={describedBy}
        >
          {LOG_LEVEL_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      );
    } else if (meta.kind === "tlsPath") {
      control = (
        <input
          id={id}
          name={field}
          type="text"
          className={`input mono${error ? " is-invalid" : ""}`}
          value={field === "tlsCertFile" ? values.tlsCertFile : values.tlsKeyFile}
          onChange={(event) =>
            updateField(
              field === "tlsCertFile" ? "tlsCertFile" : "tlsKeyFile",
              event.target.value,
            )
          }
          placeholder={"留空 = null（自动自签）；例如 certs/server.crt 或 D:\\proxy\\new\\data\\certs\\server.crt"}
          autoComplete="off"
          spellCheck={false}
          disabled={disabled}
          aria-invalid={invalid}
          aria-describedby={describedBy}
        />
      );
    } else {
      control = (
        <input
          id={id}
          name={field}
          type="text"
          className={`input mono${error ? " is-invalid" : ""}`}
          value={values.adminBind}
          onChange={(event) => updateField("adminBind", event.target.value)}
          placeholder="0.0.0.0"
          autoComplete="off"
          spellCheck={false}
          disabled={disabled}
          aria-invalid={invalid}
          aria-describedby={describedBy}
        />
      );
    }

    return (
      <div key={field} className={`field${meta.wide ? ` ${styles.fieldWide}` : ""}`}>
        <div className={styles.fieldTop}>
          <div className={styles.fieldLabelWrap}>
            <label htmlFor={id} className="field-label">
              {meta.label}
            </label>
            <code className={styles.fieldKey}>{field}</code>
          </div>
          <div className={styles.badgeRow}>
            <StatusBadge tone={isHot ? "info" : "warning"}>{isHot ? "热生效" : "重启生效"}</StatusBadge>
            {isPending ? (
              <StatusBadge tone="danger" dot>
                待重启生效
              </StatusBadge>
            ) : null}
          </div>
        </div>
        {control}
        <p id={hintId(field)} className="field-hint">
          {meta.description}
        </p>
        <p id={ruleId(field)} className={styles.ruleLine}>
          范围/规则：{meta.ruleText}
          {meta.unit ? `；单位：${meta.unit}` : ""}；默认值：{meta.defaultText}。
        </p>
        <p className={styles.effectiveLine}>
          当前生效值：
          <span className={styles.effectiveValue}>{effectiveDisplay(view, field)}</span>
          {isPending ? (
            <span className={styles.effectivePending}>待重启生效（当前进程仍使用此生效值）</span>
          ) : null}
        </p>
        {error ? (
          <p id={errorId(field)} className="field-error" role="alert">
            {error}
          </p>
        ) : null}
      </div>
    );
  };

  return (
    <form
      ref={formRef}
      className={styles.editor}
      onSubmit={(event) => void handleSubmit(event)}
      noValidate
      aria-busy={saving || undefined}
    >
      {submitError ? (
        <div className={styles.formAlert}>
          <ErrorBanner
            title={submitError.title}
            message={submitError.message}
            details={submitError.details}
            onRetry={() => formRef.current?.requestSubmit()}
            retryLabel="重试保存"
            retrying={saving}
            onDismiss={() => setSubmitError(null)}
          />
        </div>
      ) : null}

      {notice ? (
        <div className="alert alert-info" role="status">
          <div className="alert-content">
            <p className="alert-text">{notice}</p>
          </div>
        </div>
      ) : null}

      {CONFIG_SECTIONS.map((section) => (
        <section key={section.id} className="card" aria-labelledby={`config-section-${section.id}`}>
          <div className="card-header">
            <div>
              <h2 className="card-title" id={`config-section-${section.id}`}>
                {section.title}
              </h2>
              <p className="card-subtitle">{section.description}</p>
            </div>
          </div>
          <div className="card-body">
            <div className={styles.fieldsGrid}>{section.fields.map((field) => renderField(field))}</div>
          </div>
        </section>
      ))}

      <section className="card" aria-labelledby="config-section-readonly">
        <div className="card-header">
          <div>
            <h2 className="card-title" id="config-section-readonly">
              只读信息
            </h2>
            <p className="card-subtitle">
              部署级只读项（数据目录、静态资源目录、指标数据库路径、服务端版本）；启动时确定，不提供输入控件。
            </p>
          </div>
        </div>
        <div className="card-body">
          <div className={styles.readonlyGrid}>
            {CONFIG_READONLY_META.map((item) => (
              <div key={item.key} className={styles.readonlyItem} data-readonly-field={item.key}>
                <div className={styles.readonlyTop}>
                  <div className={styles.readonlyLabelWrap}>
                    <span className={styles.readonlyLabel}>{item.label}</span>
                    <code className={styles.fieldKey}>{item.key}</code>
                  </div>
                  <StatusBadge tone="muted">只读 · 启动时确定</StatusBadge>
                </div>
                <code className={styles.readonlyValue}>{readOnlyDisplay(view.readOnly, item.key)}</code>
                <p className={styles.readonlyDesc}>{item.description}</p>
              </div>
            ))}
          </div>
        </div>
      </section>

      <div className={styles.formFooter}>
        <div className={styles.dirtyInfo}>
          {dirtyCount > 0 ? (
            <>
              未保存的更改：<span className={styles.dirtyCount}>{dirtyCount}</span> 项（保存时仅提交变更字段）
            </>
          ) : (
            "当前无未保存的修改"
          )}
        </div>
        <div className={styles.formButtons}>
          <button type="button" className="btn btn-secondary btn-sm" onClick={onReloadClick} disabled={saving || reloading}>
            {reloading ? <Spinner size={14} decorative /> : null}
            <span>{reloading ? "重新加载中…" : "重新加载"}</span>
          </button>
          <button type="button" className="btn btn-secondary btn-sm" onClick={resetToInitial} disabled={saving || dirtyCount === 0}>
            重置修改
          </button>
          <button type="submit" className="btn btn-primary btn-sm" disabled={saving}>
            {saving ? (
              <>
                <Spinner size={14} decorative />
                <span>保存中…</span>
              </>
            ) : (
              "保存修改"
            )}
          </button>
        </div>
      </div>
    </form>
  );
}
