output "account_id" {
  value = data.aws_caller_identity.current.account_id
}

output "region" {
  value = local.region
}

output "cluster_name" {
  value = aws_eks_cluster.poc.name
}

output "cluster_endpoint" {
  value = aws_eks_cluster.poc.endpoint
}

output "cluster_ca" {
  value = aws_eks_cluster.poc.certificate_authority[0].data
}

output "eks_private_subnets" {
  value = values(aws_subnet.private)[*].id
}

output "eks_node_security_group" {
  value = aws_eks_cluster.poc.vpc_config[0].cluster_security_group_id
}

output "sandbox_node_role" {
  value = aws_iam_role.nodes["sandbox"].arn
}

output "ecr_repositories" {
  value = { for name, repository in aws_ecr_repository.images : name => repository.repository_url }
}

output "aurora_endpoint" {
  value = aws_rds_cluster.database.endpoint
}

output "aurora_cluster_identifier" {
  value = aws_rds_cluster.database.cluster_identifier
}

output "aurora_master_secret_arn" {
  value = aws_rds_cluster.database.master_user_secret[0].secret_arn
}

output "database_name" {
  value = aws_rds_cluster.database.database_name
}

output "dashboard_subnets" {
  value = values(aws_subnet.private)[*].id
}

output "dashboard_security_group" {
  value = aws_security_group.dashboard.id
}

output "dashboard_cluster_name" {
  value = aws_ecs_cluster.dashboard.name
}

output "dashboard_url" {
  value = var.enable_public_endpoints ? "https://${local.domain}" : null
}

output "relay_host" {
  value = local.relay_host
}

output "relay_instance_id" {
  value = aws_instance.relay.id
}

output "relay_ip" {
  value = aws_eip.relay.public_ip
}

output "dns_name_servers" {
  value = aws_route53_zone.poc.name_servers
}

output "dns_zone_id" {
  value = aws_route53_zone.poc.zone_id
}
