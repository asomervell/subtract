variable "expected_account_id" {
  description = "Account ID of the dedicated Subtract POC member account."
  type        = string

  validation {
    condition = can(regex("^[0-9]{12}$", var.expected_account_id)) && !contains(
      ["940083636136", "299248408064"], var.expected_account_id,
    )
    error_message = "Supply the dedicated 12-digit POC account ID. The organization payer and retired pilot accounts are excluded."
  }
}

variable "enable_public_endpoints" {
  description = "Enable the HTTPS dashboard after DNS delegation, artifact publication, and credential setup."
  type        = bool
  default     = false
}

variable "dashboard_image" {
  description = "Immutable digest of the ARM64 dashboard image in this account's dashboard repository."
  type        = string
  default     = null

  validation {
    condition     = var.dashboard_image == null || can(regex("@sha256:[0-9a-f]{64}$", var.dashboard_image))
    error_message = "The dashboard image must be pinned by SHA-256 digest."
  }
}

variable "dashboard_environment" {
  description = "Dashboard configuration that can appear in OpenTofu state and ECS task definitions."
  type        = map(string)
  default     = {}
}

variable "dashboard_secret_parameters" {
  description = "Map of dashboard variable names to existing SSM SecureString parameter ARNs under /subtract-poc/."
  type        = map(string)
  default     = {}

  validation {
    condition = alltrue([
      for arn in values(var.dashboard_secret_parameters) :
      can(regex("^arn:aws:ssm:us-west-1:[0-9]{12}:parameter/subtract-poc/[A-Za-z0-9_./-]+$", arn))
    ])
    error_message = "Use full us-west-1 SSM parameter ARNs under /subtract-poc/."
  }
}

variable "sandbox_node_limit" {
  description = "Maximum on-demand m8g.2xlarge sandbox nodes in the POC pool."
  type        = number
  default     = 1

  validation {
    condition     = contains([1, 2], var.sandbox_node_limit)
    error_message = "Use one or two sandbox nodes for the POC."
  }
}

variable "enable_relay_endpoint" {
  description = "Expose the relay for TLS after DNS delegation and the fail-closed admission check."
  type        = bool
  default     = false
}
