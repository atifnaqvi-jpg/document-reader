/**
 * P3.9.2: the signing ceremony panel persists state and leads into the confirm-seal dialog.
 *
 * The two acceptance facts are exercised here through the real `invoke.ts` layer: a ceremony
 * closed mid-way reopens with the same draft, and a rejected ceremony is a recorded state that
 * does not touch the document. The backend's own persistence across a database close is covered in
 * `src-tauri/tests/signing_ceremony.rs`.
 */

import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { installFakeBackend, type FakeBackend } from "../test/tauri";
import { SigningCeremonyPanel } from "./SigningCeremonyPanel";
import type { SignatureField, SigningCeremony } from "../api/types";

const savedPath = vi.hoisted(() => ({ path: null as string | null }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => null),
  save: vi.fn(async () => savedPath.path),
}));

let backend: FakeBackend | null = null;

afterEach(() => {
  backend?.teardown();
  backend = null;
  savedPath.path = null;
  vi.restoreAllMocks();
});

function ceremony(overrides: Partial<SigningCeremony> = {}): SigningCeremony {
  return {
    documentId: "doc-1",
    state: "unsigned",
    pfxPath: null,
    storeCertificateDerHex: null,
    certificationLevel: null,
    reason: null,
    location: null,
    signedPath: null,
    lastFailure: null,
    updatedAt: 0,
    ...overrides,
  };
}

function certificate(overrides: Record<string, unknown> = {}) {
  return {
    derHex: "30aa",
    subject: "CN=Ada Lovelace",
    issuer: "CN=Test CA",
    serialHex: "01",
    keyAlgorithm: "RSA",
    notBefore: "2020-01-01T00:00:00Z",
    notAfter: "2040-01-01T00:00:00Z",
    canSign: true,
    expired: false,
    ...overrides,
  };
}

function stubTrust(fake: FakeBackend) {
  fake.on("list_trust_anchors", () => []);
  fake.on("list_trust_crls", () => []);
}

function signatureField(overrides: Partial<SignatureField> = {}): SignatureField {
  return {
    id: "field-1",
    documentId: "doc-1",
    owner: "Ada Lovelace",
    state: "unsigned",
    createdAt: 1,
    signedAt: null,
    ...overrides,
  };
}

describe("P3.9.2: the signing ceremony panel", () => {
  it("resumes a persisted mid-ceremony state and prefills the confirm-seal dialog", async () => {
    backend = installFakeBackend();
    backend.on("signing_ceremony", () =>
      ceremony({
        state: "partially-signed",
        pfxPath: "/tmp/signer.pfx",
        certificationLevel: 2,
        reason: "approve the report",
        location: "Leeds",
      }),
    );
    backend.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
    backend.on("list_signature_fields", () => []);
    backend.on("begin_signing_ceremony", () =>
      ceremony({
        state: "partially-signed",
        pfxPath: "/tmp/signer.pfx",
        certificationLevel: 2,
        reason: "approve the report",
        location: "Leeds",
        updatedAt: 1,
      }),
    );
    stubTrust(backend);

    render(<SigningCeremonyPanel documentId="doc-1" />);

    const panel = await screen.findByRole("region", { name: "Signing ceremony" });
    expect(await within(panel).findByText("partially signed")).toBeInTheDocument();
    expect(within(panel).getByText("/tmp/signer.pfx")).toBeInTheDocument();
    expect(within(panel).getByText("Certification P=2")).toBeInTheDocument();
    expect(within(panel).getByText("approve the report")).toBeInTheDocument();

    // The confirm-seal step is still a dialog, led into by the panel.
    expect(screen.queryByRole("dialog", { name: "Sign document" })).toBeNull();
    fireEvent.click(within(panel).getByRole("button", { name: "Sign…" }));
    const dialog = await screen.findByRole("dialog", { name: "Sign document" });
    expect(within(dialog).getByText("/tmp/signer.pfx")).toBeInTheDocument();
    await waitFor(() =>
      expect(
        (within(dialog).getByRole("radio", { name: /Form filling and signing/ }) as HTMLInputElement)
          .checked,
      ).toBe(true),
    );
    expect(
      (within(dialog).getByLabelText(/Reason/) as HTMLInputElement).value,
    ).toBe("approve the report");
  });

  it("closing and reopening mid-ceremony resumes the same state and identity", async () => {
    let stored = ceremony();
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ({ ...stored }));
    backend.on("list_signing_certificates", () => ({ certificates: [certificate()], skipped: [] }));
    backend.on("list_signature_fields", () => []);
    backend.on("begin_signing_ceremony", (args: Record<string, unknown>) => {
      stored = ceremony({
        state: "partially-signed",
        pfxPath: (args.pfxPath as string | null) ?? null,
        storeCertificateDerHex: (args.storeCertificateDerHex as string | null) ?? null,
        certificationLevel: (args.certificationLevel as number | null) ?? null,
        reason: (args.reason as string | null) ?? null,
        location: (args.location as string | null) ?? null,
        updatedAt: 1,
      });
      return { ...stored };
    });
    stubTrust(backend);

    const first = render(<SigningCeremonyPanel documentId="doc-1" />);
    await screen.findByText("unsigned");
    fireEvent.click(screen.getByRole("button", { name: "Sign…" }));
    await waitFor(() => expect(backend!.callsTo("begin_signing_ceremony").length).toBeGreaterThan(0));
    expect(backend!.callsTo("begin_signing_ceremony")[0].documentId).toBe("doc-1");

    fireEvent.click(await screen.findByRole("radio", { name: /CN=Ada Lovelace/ }));
    await waitFor(() => expect(stored.storeCertificateDerHex).toBe("30aa"));
    await waitFor(() => expect(stored.state).toBe("partially-signed"));
    first.unmount();

    render(<SigningCeremonyPanel documentId="doc-1" />);
    const reopened = await screen.findByRole("region", { name: "Signing ceremony" });
    expect(await within(reopened).findByText("partially signed")).toBeInTheDocument();
    expect(within(reopened).getByText("Windows certificate store")).toBeInTheDocument();
  });

  it("records a rejected ceremony as a state without signing or touching the document", async () => {
    let stored = ceremony({
      state: "partially-signed",
      pfxPath: "/tmp/signer.pfx",
    });
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ({ ...stored }));
    backend.on("reject_signing_ceremony", () => {
      stored = { ...stored, state: "rejected", updatedAt: 2 };
      return { ...stored };
    });
    backend.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
    backend.on("list_signature_fields", () => []);
    stubTrust(backend);

    render(<SigningCeremonyPanel documentId="doc-1" />);
    await screen.findByText("partially signed");
    fireEvent.click(screen.getByRole("button", { name: "Reject ceremony" }));

    expect(await screen.findByText("rejected")).toBeInTheDocument();
    expect(backend!.callsTo("reject_signing_ceremony")).toEqual([{ documentId: "doc-1" }]);
    expect(backend!.callsTo("sign_document")).toHaveLength(0);
    expect(backend!.callsTo("sign_document_with_store_certificate")).toHaveLength(0);
    expect(screen.getByText(/not changed/)).toBeInTheDocument();
  });

  it("shows the sealed state and the written copy after the confirm-seal step succeeds", async () => {
    let stored = ceremony({
      state: "partially-signed",
      storeCertificateDerHex: "30aa",
    });
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ({ ...stored }));
    backend.on("list_signing_certificates", () => ({ certificates: [certificate()], skipped: [] }));
    let field = signatureField();
    backend.on("list_signature_fields", () => [{ ...field }]);
    backend.on("sign_document_with_store_certificate", () => {
      stored = {
        ...stored,
        state: "sealed",
        signedPath: "/tmp/doc (signed).pdf",
        updatedAt: 3,
      };
      field = signatureField({ state: "signed", signedAt: 3 });
      return {
        path: "/tmp/doc (signed).pdf",
        byteRange: [0, 1, 2, 3],
        contentDigest: "ab",
      };
    });
    stubTrust(backend);
    const onSigned = vi.fn();

    render(<SigningCeremonyPanel documentId="doc-1" onSigned={onSigned} />);
    await screen.findByText("partially signed");
    fireEvent.click(screen.getByRole("button", { name: "Sign…" }));
    const dialog = await screen.findByRole("dialog", { name: "Sign document" });
    await waitFor(() =>
      expect(
        (within(dialog).getByRole("button", { name: "Sign" }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    await userEvent.click(within(dialog).getByRole("button", { name: "Sign" }));

    await waitFor(() =>
      expect(backend!.callsTo("sign_document_with_store_certificate")).toHaveLength(1),
    );
    expect(await screen.findByText("sealed")).toBeInTheDocument();
    expect(screen.getByText("/tmp/doc (signed).pdf")).toBeInTheDocument();
    await waitFor(() => expect(onSigned).toHaveBeenCalled());
    await waitFor(() =>
      expect(screen.getByRole("listitem")).toHaveAttribute("data-state", "signed"),
    );
  });

  it("lists signature fields with their owner and state and adds a new field", async () => {
    let stored = [
      signatureField({ id: "f1", owner: "Ada Lovelace", state: "signed", signedAt: 5 }),
      signatureField({ id: "f2", owner: "Grace Hopper" }),
    ];
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ceremony({ state: "partially-signed" }));
    backend.on("list_signature_fields", () => stored.map((field) => ({ ...field })));
    backend.on("add_signature_field", (args: Record<string, unknown>) => {
      const added = signatureField({
        id: "f3",
        owner: args.owner as string,
        createdAt: 3,
      });
      stored = [...stored, added];
      return { ...added };
    });

    render(<SigningCeremonyPanel documentId="doc-1" />);
    const panel = await screen.findByRole("region", { name: "Signing ceremony" });
    const list = await within(panel).findByRole("list", { name: "Signature fields" });
    const rows = within(list).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent("Ada Lovelace");
    expect(rows[0]).toHaveTextContent("signed");
    expect(rows[0]).toHaveAttribute("data-state", "signed");
    expect(rows[1]).toHaveTextContent("Grace Hopper");
    expect(rows[1]).toHaveTextContent("unsigned");
    expect(rows[1]).toHaveAttribute("data-state", "unsigned");

    fireEvent.change(within(panel).getByLabelText("Field owner"), {
      target: { value: "  Alan Turing  " },
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Add field" }));
    await waitFor(() =>
      expect(backend!.callsTo("add_signature_field")).toEqual([
        { documentId: "doc-1", owner: "Alan Turing" },
      ]),
    );
    const added = await within(panel).findByText("Alan Turing");
    expect(added.closest("li")).toHaveAttribute("data-state", "unsigned");
  });

  it("saves the verification report to the path the user chose", async () => {
    savedPath.path = "/tmp/verification-report.pdf";
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ceremony());
    backend.on("list_signature_fields", () => []);
    backend.on("save_verification_report", () => null);

    render(<SigningCeremonyPanel documentId="doc-1" />);
    await screen.findByText("unsigned");
    fireEvent.click(screen.getByRole("button", { name: "Save verification report…" }));

    await waitFor(() =>
      expect(backend!.callsTo("save_verification_report")).toEqual([
        { documentId: "doc-1", path: "/tmp/verification-report.pdf" },
      ]),
    );
    expect(await screen.findByText("/tmp/verification-report.pdf")).toBeInTheDocument();
  });

  it("says the ceremony stopped partway and why when signing fails", async () => {
    const failure = "the PFX password did not open this identity";
    let stored = ceremony({
      state: "partially-signed",
      pfxPath: "/tmp/signer.pfx",
    });
    backend = installFakeBackend();
    backend.on("signing_ceremony", () => ({ ...stored }));
    backend.on("list_signing_certificates", () => ({ certificates: [], skipped: [] }));
    backend.on("list_signature_fields", () => []);
    backend.on("begin_signing_ceremony", (args: Record<string, unknown>) => {
      stored = {
        ...stored,
        state: "partially-signed",
        pfxPath: (args.pfxPath as string | null) ?? null,
        storeCertificateDerHex: (args.storeCertificateDerHex as string | null) ?? null,
        certificationLevel: (args.certificationLevel as number | null) ?? null,
        reason: (args.reason as string | null) ?? null,
        location: (args.location as string | null) ?? null,
        updatedAt: 1,
      };
      return { ...stored };
    });
    backend.on("sign_document", () => {
      stored = { ...stored, lastFailure: failure, updatedAt: 2 };
      throw { code: "SIGNATURE_BUILD_FAILED", message: failure };
    });
    stubTrust(backend);

    render(<SigningCeremonyPanel documentId="doc-1" />);
    await screen.findByText("partially signed");
    fireEvent.click(screen.getByRole("button", { name: "Sign…" }));
    const dialog = await screen.findByRole("dialog", { name: "Sign document" });
    fireEvent.change(within(dialog).getByLabelText(/Password for the private key/), {
      target: { value: "wrong" },
    });
    await userEvent.click(within(dialog).getByRole("button", { name: "Sign" }));

    const panel = await screen.findByRole("region", { name: "Signing ceremony" });
    expect(
      await within(panel).findByText(new RegExp(`stopped partway: ${failure}`)),
    ).toBeInTheDocument();
    expect(within(panel).getByText("partially signed")).toBeInTheDocument();
  });
});
