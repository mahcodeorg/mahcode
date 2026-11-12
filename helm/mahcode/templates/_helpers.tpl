{{/*
Expand the name of the chart.
*/}}
{{- define "mahcode.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Create a default fully qualified app name.
*/}}
{{- define "mahcode.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- $name := default .Chart.Name .Values.nameOverride }}
{{- if contains $name .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}
{{- end }}

{{/*
Common labels
*/}}
{{- define "mahcode.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
app.kubernetes.io/name: {{ include "mahcode.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{/*
Selector labels
*/}}
{{- define "mahcode.selectorLabels" -}}
app.kubernetes.io/name: {{ include "mahcode.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/*
Health probe shell command. The bearer token is piped to curl on stdin
(`-H @-`) so it never appears in a process command line (/proc/<pid>/cmdline
is world-readable). In secretsAsFiles mode the probe runs as the container
user (root) and reads the root-only token file.
*/}}
{{- define "mahcode.healthProbe" -}}
{{- if .Values.secretsAsFiles -}}
printf 'Authorization: Bearer %s\n' "$(cat {{ .Values.secretsMountPath }}/api-token)" | curl -sf -H @- http://127.0.0.1:{{ .Values.service.port }}/api/health >/dev/null
{{- else -}}
printf 'Authorization: Bearer %s\n' "$MAHCODE_API_TOKEN" | curl -sf -H @- http://127.0.0.1:{{ .Values.service.port }}/api/health >/dev/null
{{- end -}}
{{- end -}}
