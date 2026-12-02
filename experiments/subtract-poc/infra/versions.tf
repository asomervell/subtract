terraform {
  required_version = ">= 1.10.0, < 2.0.0"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }
}

provider "aws" {
  region              = local.region
  allowed_account_ids = [var.expected_account_id]

  default_tags {
    tags = local.tags
  }
}

data "aws_caller_identity" "current" {}
data "aws_partition" "current" {}

locals {
  region       = "us-west-1"
  project      = "subtract-poc"
  domain       = "poc.subtractos.com"
  relay_host   = "relay.${local.domain}"
  tags         = { Project = local.project, Environment = "poc" }
  repositories = toset(["dashboard", "provisioner", "workspace", "gateway", "derper"])
}
