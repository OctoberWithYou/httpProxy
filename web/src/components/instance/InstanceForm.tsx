"use client";

import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { getErrorDetails, instancesApi } from "@/lib/api";
import { instanceStateLabel, instanceStateTone } from "@/lib/format";
import type { ErrorDetail, Instance, InstanceCreate, InstancePatch } from "@/lib/types";
import {
  INSTANCE_FORM_FIELD_HINTS,
  INSTANCE_FORM_FIELD_LABELS,
  INSTANCE_NUMERIC_FIELD_RULES,
  createDefaultFormValues,
  instanceToFormValues,
  isInstanceFormField,
  isStructuralField,
  toInstanceCreate,
  toInstancePatch,
  validateInstanceForm,
  type InstanceFormErrors,
  type InstanceFormField,
  type InstanceFormMode,
  type InstanceFormValues,
  type NumericFormField,
} from "./instanceFormModel";
import { describeInstanceError } from "./instancePresentation";
import styles from "./instance.module.css";

interface SharedInstanceFormProps {
  csrfToken: string | null;
  /** 取消 / 关闭表单（提交中会被内部拦截）。 */
  onCancel(): void;
  /** 创建或保存成功后回调（父组件关闭表单、Toast 并立即刷新列表）。 */
  onSaved(instance: Instance, mode: InstanceFormMode): void | Promise<void>;
}

/** 新建（无初值）或编辑（携带打开表单时的实例快照）共用的抽屉表单属性。 */
export type InstanceFormProps =
  | (SharedInstanceFormProps & { mode: "create"; initialInstance?: undefined })
  | (SharedInstanceFormProps & { mode: "edit"; initialInstance: Instance });

const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "[href]",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

const fieldId = (field: InstanceFormField): string => `instance-form-${field}`;
const hintId = (field: InstanceFormField): string => `instance-form-${field}-hint`;
const errorId = (field: InstanceFormField): string => `instance-form-${field}-error`;

/**
 * 实例新建 / 编辑抽屉表单（WP-FE-1）。
 *
 * - 覆盖 config.md §4.2 全部 15 个可配置字段；新建时预填服务端默认值，编辑时回填当前值并只读展示
 *   id / status / desiredState。编辑运行中的实例时结构字段禁用并提示「需先停止实例」。
 * - 前端校验必填 / 整数范围 / 令牌格式 / 目标主机明显非法格式；提交时提交规范化后的数组与数字。
 * - 服务端 422 details 映射到字段错误（其余明细进顶部错误条）；409（端口/名称冲突、运行中不可改结构字段）
 *   与网络/5xx 显示中文可读提示（含错误码与处置建议），表单不关闭、已填内容不丢失。
 * - 提交期间禁用按钮与 Esc/遮罩关闭，防重复提交；打开时聚焦首个输入框，Tab 焦点限制在抽屉内，关闭恢复原焦点。
 */
export function InstanceForm(props: InstanceFormProps): ReactNode {
  const { mode, csrfToken, onCancel, onSaved } = props;
  const initialInstance: Instance | null = props.mode === "edit" ? props.initialInstance : null;
  const isEdit = mode === "edit" && initialInstance !== null;

  const [values, setValues] = useState<InstanceFormValues>(() =>
    props.mode === "edit" ? instanceToFormValues(props.initialInstance) : createDefaultFormValues(),
  );
  const [fieldErrors, setFieldErrors] = useState<InstanceFormErrors>({});
  const [submitError, setSubmitError] = useState<{ message: string; details: ErrorDetail[] } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const submittingRef = useRef(false);
  const formRef = useRef<HTMLFormElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const bodyRef = useRef<HTMLDivElement | null>(null);
  const nameInputRef = useRef<HTMLInputElement | null>(null);
  const titleId = useId();

  // 打开时把焦点移入表单并记录原焦点；关闭 / 卸载时恢复原焦点。
  useEffect(() => {
    const previousFocus = document.activeElement;
    nameInputRef.current?.focus({ preventScroll: true });
    return () => {
      if (previousFocus instanceof HTMLElement && previousFocus.isConnected) {
        previousFocus.focus({ preventScroll: true });
      }
    };
  }, []);

  // 抽屉打开期间锁定背景滚动。
  useEffect(() => {
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  }, []);

  // 键盘：Esc 取消（提交中忽略）；Tab 焦点在抽屉内循环。
  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      const dialog = dialogRef.current;
      if (!dialog) return;
      if (event.key === "Escape") {
        event.preventDefault();
        if (!submittingRef.current) onCancel();
        return;
      }
      if (event.key !== "Tab") return;
      const focusable = Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (!first || !last) {
        event.preventDefault();
        dialog.focus({ preventScroll: true });
        return;
      }
      const active = document.activeElement;
      const inside = active instanceof Node && dialog.contains(active);
      if (event.shiftKey) {
        if (!inside || active === first || active === dialog) {
          event.preventDefault();
          last.focus();
        }
      } else if (!inside || active === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown, true);
    return () => document.removeEventListener("keydown", handleKeyDown, true);
  }, [onCancel]);

  const structureLocked = isEdit && initialInstance !== null && initialInstance.status.state !== "stopped";
  const tokenHint = isEdit
    ? "留空或保持不变则不修改当前令牌；如需更换可直接填写新令牌（16–128 位，仅字母、数字、下划线和连字符），或关闭表单后在令牌面板中重新生成。"
    : "可选：16–128 位，仅字母、数字、下划线和连字符；留空由服务端自动生成 43 字符令牌。";

  const hintFor = (field: InstanceFormField): string =>
    field === "tunnelToken" ? tokenHint : INSTANCE_FORM_FIELD_HINTS[field];

  const describedBy = (field: InstanceFormField): string =>
    fieldErrors[field] ? `${hintId(field)} ${errorId(field)}` : hintId(field);

  const updateField = useCallback(<K extends keyof InstanceFormValues>(field: K, value: InstanceFormValues[K]) => {
    setValues((previous) => ({ ...previous, [field]: value }));
    setFieldErrors((previous) => {
      if (!(field in previous)) return previous;
      const next = { ...previous };
      delete next[field];
      return next;
    });
    setNotice(null);
  }, []);

  const handleOverlayMouseDown = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (event.target === event.currentTarget && !submittingRef.current) onCancel();
  };

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (submittingRef.current) return;
    setNotice(null);
    setSubmitError(null);

    const { errors, parsed } = validateInstanceForm(values);
    setFieldErrors(errors);
    if (parsed === null) {
      // 校验失败：保留用户输入，聚焦/滚动到表单顶部让错误可见（字段错误同时显示在各字段下方）。
      bodyRef.current?.scrollTo({ top: 0 });
      return;
    }

    let request: { mode: "create"; payload: InstanceCreate } | { mode: "edit"; id: string; payload: InstancePatch };
    if (props.mode === "create") {
      request = { mode: "create", payload: toInstanceCreate(parsed) };
    } else {
      const patch = toInstancePatch(parsed, props.initialInstance);
      if (Object.keys(patch).length === 0) {
        setNotice("未检测到任何修改，无需保存。");
        return;
      }
      request = { mode: "edit", id: props.initialInstance.id, payload: patch };
    }

    submittingRef.current = true;
    setSubmitting(true);
    try {
      const saved =
        request.mode === "create"
          ? await instancesApi.create(request.payload, csrfToken)
          : await instancesApi.update(request.id, request.payload, csrfToken);
      await onSaved(saved, request.mode);
    } catch (error) {
      // 服务端 422 details 映射到字段级错误；未知字段/冲突明细保留在顶部错误条。
      const details = getErrorDetails(error);
      const nextFieldErrors: InstanceFormErrors = {};
      const otherDetails: ErrorDetail[] = [];
      for (const detail of details) {
        if (isInstanceFormField(detail.field)) {
          const previous = nextFieldErrors[detail.field];
          nextFieldErrors[detail.field] = previous ? `${previous}；${detail.message}` : detail.message;
        } else {
          otherDetails.push(detail);
        }
      }
      setFieldErrors(nextFieldErrors);
      setSubmitError({
        message: describeInstanceError(error, props.mode === "create" ? "创建实例" : "保存实例"),
        details: otherDetails,
      });
      bodyRef.current?.scrollTo({ top: 0 });
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  };

  /** 渲染一个整数输入字段（type=number + min/max/step；结构字段在运行中禁用）。 */
  const renderNumericField = (field: NumericFormField): ReactNode => {
    const label = INSTANCE_FORM_FIELD_LABELS[field];
    const rule = INSTANCE_NUMERIC_FIELD_RULES[field];
    const locked = structureLocked && isStructuralField(field);
    const error = fieldErrors[field];
    return (
      <div key={field} className="field">
        <label htmlFor={fieldId(field)} className={`field-label ${styles.requiredLabel}`}>
          {label}
        </label>
        <input
          id={fieldId(field)}
          name={field}
          type="number"
          inputMode="numeric"
          step={1}
          min={rule.min}
          max={rule.max}
          className={`input${error ? " is-invalid" : ""}`}
          value={values[field]}
          onChange={(event) => updateField(field, event.target.value)}
          disabled={submitting || locked}
          aria-required="true"
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy(field)}
        />
        <p id={hintId(field)} className="field-hint">
          {hintFor(field)}
          {locked ? "（需先停止实例）" : ""}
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
    <div className={styles.drawerOverlay} onMouseDown={handleOverlayMouseDown}>
      <div
        ref={dialogRef}
        className={styles.drawer}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-busy={submitting || undefined}
        tabIndex={-1}
      >
        <form ref={formRef} className={styles.drawerForm} onSubmit={(event) => void handleSubmit(event)} noValidate>
          <header className={styles.drawerHeader}>
            <div className={styles.drawerHeading}>
              <h2 id={titleId} className={styles.drawerTitle}>
                {props.mode === "edit" ? `编辑实例 · ${props.initialInstance.name}` : "新建实例"}
              </h2>
              <p className={styles.drawerSubtitle}>
                填写实例的 15 个可配置字段（带 <span aria-hidden="true">*</span> 为必填项）；保存后列表会立即刷新。
              </p>
            </div>
            <button
              type="button"
              className={styles.iconButton}
              onClick={onCancel}
              disabled={submitting}
              aria-label="关闭表单"
            >
              ×
            </button>
          </header>

          <div ref={bodyRef} className={styles.drawerBody}>
            {submitError ? (
              <div className={styles.formAlert}>
                <ErrorBanner
                  title={props.mode === "create" ? "创建实例失败" : "保存实例失败"}
                  message={submitError.message}
                  details={submitError.details}
                  onRetry={() => formRef.current?.requestSubmit()}
                  retryLabel="重试保存"
                  retrying={submitting}
                  onDismiss={() => setSubmitError(null)}
                />
              </div>
            ) : null}

            {notice ? (
              <div className={`alert alert-info ${styles.formAlert}`} role="status">
                <div className="alert-content">
                  <p className="alert-text">{notice}</p>
                </div>
              </div>
            ) : null}

            {structureLocked && initialInstance ? (
              <div className={`alert alert-warning ${styles.formAlert}`} role="note">
                <div className="alert-content">
                  <p className="alert-title">实例正在运行（{instanceStateLabel(initialInstance.status.state)}）</p>
                  <p className="alert-text">
                    结构字段（代理端口、隧道端口、目标协议、目标主机、目标端口）已禁用，需先停止实例后才能修改；其余热字段可直接保存并生效。
                  </p>
                </div>
              </div>
            ) : null}

            {isEdit && initialInstance ? (
              <div className={styles.readonlyGrid}>
                <div className={styles.readonlyItem}>
                  <div className={styles.readonlyLabel}>实例 ID（只读）</div>
                  <div className={`${styles.readonlyValue} mono`}>{initialInstance.id}</div>
                </div>
                <div className={styles.readonlyItem}>
                  <div className={styles.readonlyLabel}>当前状态（只读）</div>
                  <div className={styles.readonlyValue}>
                    <StatusBadge tone={instanceStateTone(initialInstance.status.state)} dot>
                      {instanceStateLabel(initialInstance.status.state)}
                    </StatusBadge>
                    <span className="mono">{initialInstance.status.state}</span>
                  </div>
                </div>
                <div className={styles.readonlyItem}>
                  <div className={styles.readonlyLabel}>期望状态（只读）</div>
                  <div className={styles.readonlyValue}>
                    <span>{initialInstance.desiredState === "running" ? "运行中" : "已停止"}</span>
                    <span className="mono">{initialInstance.desiredState}</span>
                  </div>
                </div>
              </div>
            ) : null}

            <div className="form-grid">
              <div className={`field ${styles.fieldWide}`}>
                <label htmlFor={fieldId("name")} className={`field-label ${styles.requiredLabel}`}>
                  实例名称
                </label>
                <input
                  ref={nameInputRef}
                  id={fieldId("name")}
                  name="name"
                  type="text"
                  className={`input${fieldErrors.name ? " is-invalid" : ""}`}
                  value={values.name}
                  onChange={(event) => updateField("name", event.target.value)}
                  placeholder="例如 api-a"
                  autoComplete="off"
                  maxLength={128}
                  disabled={submitting}
                  aria-required="true"
                  aria-invalid={fieldErrors.name ? true : undefined}
                  aria-describedby={describedBy("name")}
                />
                <p id={hintId("name")} className="field-hint">{hintFor("name")}</p>
                {fieldErrors.name ? (
                  <p id={errorId("name")} className="field-error" role="alert">{fieldErrors.name}</p>
                ) : null}
              </div>

              {renderNumericField("proxyPort")}
              {renderNumericField("tunnelPort")}

              <div className="field">
                <label htmlFor={fieldId("targetScheme")} className={`field-label ${styles.requiredLabel}`}>
                  目标协议
                </label>
                <select
                  id={fieldId("targetScheme")}
                  name="targetScheme"
                  className={`select${fieldErrors.targetScheme ? " is-invalid" : ""}`}
                  value={values.targetScheme}
                  onChange={(event) => updateField("targetScheme", event.target.value === "https" ? "https" : "http")}
                  disabled={submitting || structureLocked}
                  aria-invalid={fieldErrors.targetScheme ? true : undefined}
                  aria-describedby={describedBy("targetScheme")}
                >
                  <option value="http">http</option>
                  <option value="https">https</option>
                </select>
                <p id={hintId("targetScheme")} className="field-hint">{hintFor("targetScheme")}{structureLocked ? "（需先停止实例）" : ""}</p>
                {fieldErrors.targetScheme ? (
                  <p id={errorId("targetScheme")} className="field-error" role="alert">{fieldErrors.targetScheme}</p>
                ) : null}
              </div>

              <div className="field">
                <label htmlFor={fieldId("targetHost")} className={`field-label ${styles.requiredLabel}`}>
                  目标主机
                </label>
                <input
                  id={fieldId("targetHost")}
                  name="targetHost"
                  type="text"
                  className={`input${fieldErrors.targetHost ? " is-invalid" : ""}`}
                  value={values.targetHost}
                  onChange={(event) => updateField("targetHost", event.target.value)}
                  placeholder="例如 127.0.0.1、::1 或 api.internal"
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  maxLength={300}
                  disabled={submitting || structureLocked}
                  aria-required="true"
                  aria-invalid={fieldErrors.targetHost ? true : undefined}
                  aria-describedby={describedBy("targetHost")}
                />
                <p id={hintId("targetHost")} className="field-hint">{hintFor("targetHost")}{structureLocked ? "（需先停止实例）" : ""}</p>
                {fieldErrors.targetHost ? (
                  <p id={errorId("targetHost")} className="field-error" role="alert">{fieldErrors.targetHost}</p>
                ) : null}
              </div>

              {renderNumericField("targetPort")}
              {renderNumericField("compressionLevel")}

              <div className={`field ${styles.fieldWide}`}>
                <div className="field-label-row">
                  <label htmlFor={fieldId("ipWhitelist")} className="field-label">IP 白名单</label>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => updateField("ipWhitelist", "0.0.0.0/0\n::/0")}
                    disabled={submitting}
                  >
                    允许所有 IP
                  </button>
                </div>
                <textarea
                  id={fieldId("ipWhitelist")}
                  name="ipWhitelist"
                  className={`textarea${fieldErrors.ipWhitelist ? " is-invalid" : ""}`}
                  rows={4}
                  value={values.ipWhitelist}
                  onChange={(event) => updateField("ipWhitelist", event.target.value)}
                  placeholder={"每行一条 IP 或 CIDR，例如：\n127.0.0.1\n10.0.0.0/8\n# 以 # 开头的行为注释"}
                  spellCheck={false}
                  disabled={submitting}
                  aria-invalid={fieldErrors.ipWhitelist ? true : undefined}
                  aria-describedby={describedBy("ipWhitelist")}
                />
                <p id={hintId("ipWhitelist")} className="field-hint">{hintFor("ipWhitelist")}</p>
                {fieldErrors.ipWhitelist ? (
                  <p id={errorId("ipWhitelist")} className="field-error" role="alert">{fieldErrors.ipWhitelist}</p>
                ) : null}
              </div>

              <div className={`field ${styles.fieldWide}`}>
                <div className="field-label-row">
                  <label htmlFor={fieldId("tunnelIpWhitelist")} className="field-label">隧道客户端 IP 白名单</label>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => updateField("tunnelIpWhitelist", "0.0.0.0/0\n::/0")}
                    disabled={submitting}
                  >
                    允许所有 IP
                  </button>
                </div>
                <textarea
                  id={fieldId("tunnelIpWhitelist")}
                  name="tunnelIpWhitelist"
                  className={`textarea${fieldErrors.tunnelIpWhitelist ? " is-invalid" : ""}`}
                  rows={4}
                  value={values.tunnelIpWhitelist}
                  onChange={(event) => updateField("tunnelIpWhitelist", event.target.value)}
                  placeholder={"每行一条 IP 或 CIDR，例如：\n127.0.0.1\n10.0.0.0/8\n# 以 # 开头的行为注释"}
                  spellCheck={false}
                  disabled={submitting}
                  aria-invalid={fieldErrors.tunnelIpWhitelist ? true : undefined}
                  aria-describedby={describedBy("tunnelIpWhitelist")}
                />
                <p id={hintId("tunnelIpWhitelist")} className="field-hint">{hintFor("tunnelIpWhitelist")}</p>
                {fieldErrors.tunnelIpWhitelist ? (
                  <p id={errorId("tunnelIpWhitelist")} className="field-error" role="alert">{fieldErrors.tunnelIpWhitelist}</p>
                ) : null}
              </div>

              <div className={`field ${styles.fieldWide}`}>
                <label htmlFor={fieldId("tunnelToken")} className="field-label">隧道令牌</label>
                <input
                  id={fieldId("tunnelToken")}
                  name="tunnelToken"
                  type="text"
                  className={`input mono${fieldErrors.tunnelToken ? " is-invalid" : ""}`}
                  value={values.tunnelToken}
                  onChange={(event) => updateField("tunnelToken", event.target.value)}
                  placeholder={isEdit ? "留空表示保持当前令牌不变" : "留空则由服务端自动生成 43 字符令牌"}
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  maxLength={256}
                  disabled={submitting}
                  aria-invalid={fieldErrors.tunnelToken ? true : undefined}
                  aria-describedby={describedBy("tunnelToken")}
                />
                <p id={hintId("tunnelToken")} className="field-hint">{hintFor("tunnelToken")}</p>
                {fieldErrors.tunnelToken ? (
                  <p id={errorId("tunnelToken")} className="field-error" role="alert">{fieldErrors.tunnelToken}</p>
                ) : null}
              </div>

              {renderNumericField("maxRequestBodyBytes")}
              {renderNumericField("maxConcurrentRequests")}
              {renderNumericField("heartbeatIntervalSeconds")}
              {renderNumericField("targetConnectTimeoutMs")}
              {renderNumericField("targetResponseHeaderTimeoutMs")}

              <div className={`field ${styles.fieldWide}`}>
                <label htmlFor={fieldId("targetTlsInsecure")} className="field-label">
                  跳过目标 TLS 证书校验
                </label>
                <div className={styles.checkboxRow}>
                  <input
                    id={fieldId("targetTlsInsecure")}
                    name="targetTlsInsecure"
                    type="checkbox"
                    className={`checkbox ${styles.autoRefreshCheckbox}`}
                    checked={values.targetTlsInsecure}
                    onChange={(event) => updateField("targetTlsInsecure", event.target.checked)}
                    disabled={submitting}
                    aria-describedby={describedBy("targetTlsInsecure")}
                  />
                  <span id={hintId("targetTlsInsecure")} className={styles.checkboxText}>
                    {hintFor("targetTlsInsecure")}
                  </span>
                </div>
                {fieldErrors.targetTlsInsecure ? (
                  <p id={errorId("targetTlsInsecure")} className="field-error" role="alert">{fieldErrors.targetTlsInsecure}</p>
                ) : null}
              </div>
            </div>
          </div>

          <footer className={styles.drawerFooter}>
            <button type="button" className="btn btn-secondary" onClick={onCancel} disabled={submitting}>
              取消
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? (
                <>
                  <Spinner size={14} decorative />
                  <span>{props.mode === "create" ? "创建中…" : "保存中…"}</span>
                </>
              ) : props.mode === "create" ? (
                "创建实例"
              ) : (
                "保存修改"
              )}
            </button>
          </footer>
        </form>
      </div>
    </div>
  );
}
