{{/* vim: set filetype=mustache: */}}
{{/*
Expand the name of the chart.
*/}}
{{- define "raoa.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 43 | trimSuffix "-" -}}
{{- end -}}

{{/*
Create a default fully qualified app name.
We truncate at 63 chars because some Kubernetes name fields are limited to this (by the DNS naming spec).
If release name contains chart name it will be used as a full name.
*/}}
{{- define "raoa.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- $name := default .Chart.Name .Values.nameOverride -}}
{{- if contains $name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}
{{- end -}}

{{/*
Create chart name and version as used by the chart label.
*/}}
{{- define "raoa.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{/*
Common labels
*/}}
{{- define "raoa.labels" -}}
helm.sh/chart: {{ include "raoa.chart" . }}
{{ include "raoa.selectorLabels" . }}
{{- if .Chart.AppVersion }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}

{{/*
Selector labels
*/}}
{{- define "raoa.selectorLabels" -}}
app.kubernetes.io/name: {{ include "raoa.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}
{{- define "raoa.viewerSelectorLabels" -}}
{{ include "raoa.selectorLabels" . }}
app.kubernetes.io/part: viewer
{{- end -}}
{{- define "raoa.coordinatorSelectorLabels" -}}
app.kubernetes.io/name: {{ include "raoa.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/part: coordinator
{{- end -}}
{{- define "raoa.imageProcessorSelectorLabels" -}}
app.kubernetes.io/name: {{ include "raoa.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/part: image-processor
{{- end -}}
{{- define "raoa.elMonitorSelectorLabels" -}}
app.kubernetes.io/name: {{ include "raoa.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/part: el-monitor
{{- end -}}
{{/*
Create the name of the service account to use
*/}}
{{- define "raoa.serviceAccountName" -}}
{{- if .Values.serviceAccount.create -}}
    {{ default (include "raoa.fullname" .) .Values.serviceAccount.name }}
{{- else -}}
    {{ default "default" .Values.serviceAccount.name }}
{{- end -}}
{{- end -}}

{{- define "raoa.dataVolume" -}}
{{- if .Values.data.repository.override -}}
{{ toYaml .Values.data.repository.definition }}
{{- else -}}
persistentVolumeClaim:
  claimName: {{ include "raoa.name" .}}-repository
{{- end -}}
{{- end -}}

{{- define "raoa.cacheVolume" -}}
{{- if .Values.data.cache.override -}}
{{ toYaml .Values.data.cache.definition }}
{{- else -}}
persistentVolumeClaim:
  claimName: {{ include "raoa.name" . }}-cache
{{- end -}}
{{- end -}}

{{- define "raoa.importVolume" -}}
{{- if .Values.data.import.override -}}
{{ toYaml .Values.data.import.definition }}
{{- else -}}
persistentVolumeClaim:
  claimName: {{ include "raoa.name" . }}-import
{{- end -}}
{{- end -}}

{{- define "raoa.tls.name" -}}
{{- printf "%s-tls" .Values.ingress.host | replace "." "-" | trunc 63 -}}
{{- end -}}


{{- define "raoa.common.config" -}}
management.endpoints.web.exposure.include: "*"
management.server.port: {{.Values.managementPort | quote}}
server.port: {{.Values.containerPort | quote}}
grpc.port: {{.Values.grpcPort | quote}}
management.endpoint.health.show-details: always
# the probes of the pods ask /actuator/health/readiness and /actuator/health/liveness (Spring switches the groups on by itself
# on Kubernetes, this makes it explicit)
management.endpoint.health.probes.enabled: "true"
management.endpoint.health.show-components: always
raoa.repository: /data
raoa.thumbnail-dir: /cache
raoa.import-dir: /import
raoa.max-concurrent: "20"
raoa.time-zone: {{.Values.timeZone | quote}}
{{- with .Values.security.peerSecret }}
raoa.peer.secret: {{ . | quote }}
{{- end }}
server.use-forward-headers: "true"
spring.elasticsearch.uris: https://{{ include "raoa.fullname" . }}-es-http:9200
spring.elasticsearch.username: elastic
spring.elasticsearch.socket-timeout: 1m
#logging.level.org.springframework.data.elasticsearch.client.WIRE: trace
#logging.level.org.apache.kafka: debug
{{- end -}}
