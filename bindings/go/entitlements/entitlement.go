// Package entitlements verifies v1 leases with the BELF native runtime.
package entitlements

/*
#cgo LDFLAGS: -lbelf_entitlement_ffi
#include <stddef.h>
extern size_t belf_verify_lease_v1(const char*,size_t,char*,size_t);
*/
import "C"
import (
	"encoding/json"
	"unsafe"
)

type Principal struct {
	Kind              string `json:"kind"`
	ID                string `json:"id"`
	AssignmentVersion uint64 `json:"assignmentVersion"`
}

// Context is trusted local state, never extracted from the lease.
type Context struct {
	Kid                 string    `json:"kid"`
	SEC1                string    `json:"sec1"`
	Now                 uint64    `json:"now"`
	Version             string    `json:"version"`
	Iss                 string    `json:"iss"`
	Aud                 string    `json:"aud"`
	OrganizationID      string    `json:"organizationId"`
	DeviceID            string    `json:"deviceId"`
	DeviceKeyThumbprint string    `json:"deviceKeyThumbprint"`
	Principal           Principal `json:"principal"`
	Module              string    `json:"module"`
	PackageDigest       string    `json:"packageDigest"`
}
type Claims struct {
	JTI         string
	ExpiresAt   uint64
	Permissions []string
	Limits      map[string]uint64
}
type Result struct {
	Code   string
	Claims *Claims
}

func VerifyEntitlementLease(compact string, c Context) Result {
	invalid := Result{Code: "Invalid"}
	input, err := json.Marshal(map[string]any{"compact": compact, "context": c})
	if err != nil {
		return invalid
	}
	out := make([]byte, 131072)
	n := C.belf_verify_lease_v1((*C.char)(unsafe.Pointer(&input[0])), C.size_t(len(input)), (*C.char)(unsafe.Pointer(&out[0])), C.size_t(len(out)))
	var r Result
	if n == 0 || n > C.size_t(len(out)) || json.Unmarshal(out[:n], &r) != nil {
		return invalid
	}
	return r
}
