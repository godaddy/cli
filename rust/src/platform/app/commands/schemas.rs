//! Output schemas shared across `gddy platform app` commands.

use crate::output_schema::output_schema;

output_schema!(ApplicationSummary {
    "id": "string";
    "name": "string";
    "label": "string", optional;
    "description": "string", optional;
    "status": "string";
    "distributionType": "string";
    "url": "string", optional;
    "proxyUrl": "string", optional;
});

output_schema!(ApplicationInit {
    "id": "string";
    "name": "string";
    "status": "string";
    "distributionType": "string";
    "clientId": "string";
    "orgId": "string", optional;
    "url": "string";
    "proxyUrl": "string";
    "authorizationScopes": "[]string";
    "redirectUris": "[]string", optional;
    "oauthGrantTypes": "[]string", optional;
    "subscriptions": "[]object", optional;
    "filesWritten": "object";
});

output_schema!(ApplicationOnboard {
    "organizationId": "string";
    "status": "string";
    "alreadyOnboarded": "bool";
    "action": "string";
});

output_schema!(ApplicationImport {
    "id": "string";
    "name": "string";
    "status": "string";
    "distributionType": "string";
    "clientId": "string";
    "url": "string";
    "proxyUrl": "string";
    "authorizationScopes": "[]string";
    "redirectUris": "[]string", optional;
    "subscriptions": "[]object", optional;
    "filesWritten": "object";
});

output_schema!(ApplicationUpdate {
    "id": "string";
    "clientId": "string";
    "name": "string";
    "label": "string", optional;
    "description": "string", optional;
    "status": "string";
    "distributionType": "string";
    "url": "string", optional;
    "proxyUrl": "string", optional;
    "authorizationScopes": "[]string";
    "redirectUris": "[]string", optional;
});

output_schema!(ApplicationRef {
    "id": "string";
});

output_schema!(StoreEnablement {
    "name": "string";
    "status": "string";
    "releaseVersion": "string", optional;
    "id": "string", optional;
    "label": "string", optional;
});

output_schema!(ApplicationArchive {
    "id": "string";
    "name": "string";
    "label": "string", optional;
    "status": "string";
    "createdAt": "string";
    "archivedAt": "string";
});

output_schema!(ApplicationRelease {
    "id": "string", optional;
    "version": "string";
    "description": "string", optional;
    "createdAt": "string", optional;
    "nativeExtensions": "[]object", optional;
    "command": "string", optional;
    "action": "string", optional;
    "planVersion": "number", optional;
    "operation": "string", optional;
    "manifestPath": "string", optional;
    "input": "object", optional;
    "bindings": "object", optional;
    "validation": "object", optional;
    "warnings": "[]string", optional;
});

output_schema!(ValidationResult {
    "valid": "bool";
    "errors": "[]string";
    "warnings": "[]string";
});

output_schema!(ConfigAction {
    "name": "string";
    "url": "string";
});

output_schema!(ConfigSubscription {
    "name": "string";
    "url": "string";
    "events": "[]string";
});

output_schema!(ExtensionHandle {
    "name": "string";
    "handle": "string";
    "type": "string";
});

output_schema!(ExtensionBlocks {
    "source": "string";
    "type": "string";
});

output_schema!(ConfigSetting {
    "group": "string";
    "slug": "string";
    "entryPath": "string";
});

output_schema!(ConfigNativeExtension {
    "applicationId": "string";
    "operation": "string";
    "name": "string", optional;
    "supportContact": "string";
    "androidPackageName": "string";
});
