package entitlements

import (
	"encoding/json"
	"fmt"
	"os"
	"reflect"
	"testing"
)

func TestVectors(t *testing.T) {
	load := func(name string, out any) {
		data, e := os.ReadFile("../../../fixtures/security/v1/" + name + ".json")
		if e != nil {
			t.Fatal(e)
		}
		if e = json.Unmarshal(data, out); e != nil {
			t.Fatal(e)
		}
	}
	var v struct {
		Context
		Cases []struct{ ID, Compact, Expected string }
	}
	load("lease-vectors", &v)
	var lease struct {
		Context
		Modules []struct {
			ID, PackageDigest string
			Permissions       []string
		}
	}
	load("entitlement-lease", &lease)
	c := lease.Context
	m := lease.Modules[0]
	c.Kid, c.SEC1, c.Now, c.Version, c.Module, c.PackageDigest = v.Kid, v.SEC1, v.Now, v.Version, m.ID, m.PackageDigest
	for _, x := range v.Cases {
		r := VerifyEntitlementLease(x.Compact, c)
		if r.Code != x.Expected || (r.Claims != nil) != (x.Expected == "Ok") {
			t.Fatalf("%s: %v", x.ID, r)
		}
		if r.Claims != nil && !reflect.DeepEqual(m.Permissions, r.Claims.Permissions) {
			t.Fatal(x.ID)
		}
		fmt.Println("VECTOR " + x.ID)
	}
}
